# actserve — roadmap

Goal (owner, 2026-11-21): actserve takes over every VPS and network
administration feature `dotfiles` carries today, so `dotfiles` only keeps
configuration files and indexes (Baba ADR-042). Each slice: tests first,
compared with the bash behaviour, then `dotfiles` calls actserve.

## Inventory of what dotfiles does (source: `dotfiles servers --help`,
`dotfiles acteble --help`, `scripts/lib/servers.sh`, `acteble-rotate.sh`)

| dotfiles command | actserve today | Slice |
|---|---|---|
| `servers list`, inventory `servers.txt` (NAME\|SSH-TARGET\|HOSTNAME) | goes to actparc; actserve reads it (`FileServerInventory`) | 1 done |
| `servers status` (ssh hostname, ok/unreachable/wrong-host) | `actserve status [NAME]` (`FleetStatusService`, `SshHostnameProbe`) | 1 done |
| `servers audit` (hostname check, then `edge audit` over ssh with sudo; exit 0/1/3, 2 unknown) | `actserve audit NAME` (`FleetAuditService`, `SshEdgeAudit`) | 2 done (`acteble edge-audit` still dotfiles) |
| `servers bootstrap` / `apply` (reach, harden, runtime, edge, stacks, audit) | 3a done: `actserve harden NAME [--dry-run]` (sshd drop-in with rollback, ufw, fail2ban, unattended-upgrades; `HardenService`). 3b done: `actserve runtime NAME [--dry-run]` (Podman, stack directories from `dirs.txt`; no Docker, no `daemon.json`; PR #33). 3c done: `actserve edge NAME` and `actserve stacks NAME` (network, Caddy, cdn checks; starting them waits for slice 4, the deploy, and fails saying so). 3d done: `actserve bootstrap NAME [--dry-run]` and `apply` (all six steps, every declared file validated first, audit last decides the exit status). Starting Caddy/cdn: see 4d-4 | 3 done |
| `cdn-deploy`, `edge-deploy` (+ `--dry-run`) | 4d-1 removed (#56, 2026-11-28): `deploy-caddy` is gone, the Caddy is the one of `acteble_edge`, deployed by `edge-deploy`. 4d-2 done: `actserve cdn-deploy NAME [--dry-run]` (`CdnDeployService`: mkdir, copy the Quadlet units and `minio-health.sh`, `daemon-reload`, `acteble_edge` network unit, `podman login`/`pull` and Podman secrets from the tmpfs env, `systemctl --user restart` of MinIO and the checkpoint, geo prefix opened; PR #35). 4d-3 done: `actserve edge-deploy NAME [--dry-run]` (`EdgeDeployService`; ported to Podman, see "Podman, no Docker" below; `ScpRemoteCopy` passes `-r`). The real `StackDeployPort` is done (4d-4, below) | 4d done |
| `acteble status`, `logs`, `cdn-status`, `cdn-logs` | 4a done: `actserve ps NAME api\|cdn`, `actserve logs NAME api\|cdn [SERVICE]` (`ObserveService`, `SshTerminal`) | 4a done |
| `acteble edge-status` | 4b done: `actserve edge-status NAME` (secret from actesskey on the server tmpfs, removed after; `SecretStorePort`, `with_remote_env`) | 4b done |
| `acteble deploy`, `rollback` | 4c done: `actserve deploy NAME [--dry-run]`, `actserve rollback NAME [TAG] [--dry-run]` (`DeployService`, `ScpRemoteCopy`) | 4c done |
| `acteble rotate jwt\|postgres\|minio\|all` | 5b done: `actserve rotate NAME TARGET [--dry-run] [--yes]` (`RotateService`: host, files and both secrets checked first; live DB password changed first through psql on stdin, secret untouched if it fails; `actesskey kv-set`; `machine autocommit`; redeploy; no value printed) | 5b done |
| `acteble edge-backup` | 5a done: `actserve edge-backup NAME [DIR]` (`EdgeBackupService`, `SshRemoteDownload`: archive streamed byte for byte into a private 0600 file, nothing left on failure) | 5a done |
| (new) volume backup and restore (ADR-139) | done (#58): `actserve volume-backup NAME VOLUME [DIR]` (`podman volume export`), `actserve volume-restore NAME VOLUME ARCHIVE` (scp to `~/.cache/actserve-restore` 0700, `podman volume import`; refuses a volume in use or not empty) — the data half of moving the VPS | done |
| `acteble edge-audit` | 6 done: `actserve edge-audit NAME` (verb of `acteble`, same `FleetAuditService` as `audit`: host check, `sudo -n ./edge audit`, exit 0/1/3, 2 unknown) | 6 done |
| `acteble cdn-build-geo` | 7a done: `actserve cdn-build-geo NAME [--stage catalog\|tree\|publish\|all] [--dry-run]` (`GeoBuildService`: host, ghcr and cdn secrets and the signing key checked first; builder started detached with the env on the server tmpfs, removed after; logs followed to the build's exit) | 7a done |
| `acteble cdn-publish-geo` (tunnel to cdn_minio, runs `publish.sh` locally with the store keys) | none | 7b |
| Real `StackDeployPort` (bootstrap and apply start the edge and the cdn) | 4d-4 done: `ServiceStackDeploy` runs the edge and cdn deploy services on the verified target; `UnportedStackDeploy` removed (2026-11-25, no caller) | 4d-4 done |
| Delegation: dotfiles calls actserve for every row above, then drops its own commands (one PR each, after a search of every caller) | only `servers audit` (dotfiles PR #62, not merged) | 8 |

Done means (owner, 2026-11-24): every VPS feature of dotfiles runs end to end
in actserve. Slice order: 4d-4, 5, 6, 7, then 8. A row is not finished until a
parity check against the bash script is written down in `CONTEXT.md`.
| DNS, TLS, WireGuard | present (domain, adapters, API) | verify |
| `service start\|stop\|status` (local, no launchd) | out: local processes go to actparc / actautoma | - |

## Decision (owner, 2026-11-23)

Nothing for the servers passes through `dotfiles` any more. Every row above
moves to actserve; each slice is its own PR, then `dotfiles` drops the command
in a separate PR after a search of every caller (`~/Source`, `~/machine`, the
Claude settings, hooks and docs). Until a slice is merged and installed,
`dotfiles` keeps its command and delegates where actserve already has it
(`servers status`: dotfiles PR in review).

## Boundary (owner, 2026-11-21)

actserve administers how things run (status, audit, bootstrap, deploy, rotate,
backup). actparc lists who holds what (inventory of machines, volumes,
servers). Slice 1 therefore reads the server inventory from actparc instead of
owning `servers.txt`.

## Rules

No silent failure, `--dry-run` on every mutating action, nothing removed,
secrets via actesskey never printed, 100 % TDD with failure-path tests.

## Podman, no Docker (owner, 2026-11-25: "option A")

The VPS runs rootless Podman with Quadlet units only (Docker purged, `remove-docker-from-vps`).
Every actserve command that runs `docker` on it moves to `podman` and `systemctl --user`, over the
plain ssh login user (no sudo, no XDG_RUNTIME_DIR; secrets by `podman secret create`, value on stdin).
Names: unit `acteble_<stack>-<service>.service`, container `systemd-acteble_<stack>-<service>`.
One PR per command. Done: no Docker script is left in `src` (#56, 2026-11-28); only third-party `linuxserver/docker-*` URLs and the guard tests name it.

| Command | State |
|---|---|
| `ps`, `logs`, `edge-status`, `edge-audit` | session `remove-docker-from-vps`, branch `feat/podman-ps-audit` |
| `cdn-build-geo` | done (`podman run` with `--secret`, `domain/podman.rs::ghcr_wrapped`) |
| `edge-backup` | done (`podman ps` on `systemd-acteble_edge-caddy`, `podman run --volumes-from`) |
| `edge-deploy` | done (5 items: prepare, copy `Caddyfile` `sites/` `quadlet/`, units into `~/.config/containers/systemd`, binary by `podman pull/create/cp`, start by `./edge up --runtime podman`; needs the edge image built from `acteble_edge` `feat/podman-runtime`) |
| `cdn-deploy`, `runtime`, `stacks` | merged (#35, `feat/podman-bootstrap`) |
| `deploy`, `rollback`, `rotate` (api) | done on the units of `acteble_api` branch `feat/podman-quadlet` (not merged yet, so no real run before it is): `deploy` has items `prepare`, `copy` (10 files of `server/quadlet`), `restart` (secrets by `podman secret create --replace`, `api.env` for the settings, units started, API restarted); `rollback` retags `:TAG` as `:latest` and restarts, ghcr token only. `rotate` redeploys through `deploy`. `domain/deploy.rs` keeps `deploy_script`, `rollback_script`, `API_COMPOSE_FILES` until a search of callers allows removing them |
| `cdn-publish-geo` | frozen: `publish.sh` left `acteble_cdn`; Podman version after the CDN branch merges |
| Delegation from dotfiles (slice 8) | only for commands already ported and valid |

**Known limit before the first real API deploy (2026-11-26).** Behind rootless Podman 5.7.0 (Ubuntu 26.04, passt 0.0~git20260120) a published port on a bridge network goes through `rootlessport`, which rewrites the client address to `10.89.0.x`: Caddy has no `trusted_proxies` and the API's rate limiter keys on the first `X-Forwarded-For` hop, so every client would share one quota. `rootless_port_forwarder="pasta"` (Podman PR #28478, May 2026) keeps the real address, but Podman 5.7 does not know the option and the host repositories carry nothing newer. Until Podman is newer, or the edge leaves the bridge (`Network=pasta` plus upstreams published on `127.0.0.1`, an `acteble_edge` redesign), the API stays undeployed (`stacks.txt` `api|held`).

**Way out chosen (2026-11-27).** `rootless_port_forwarder="pasta"` exists in Podman 6 (experimental, default still `rootlessport`; issue podman-container-tools/podman#29727, PR #28478), but Podman 6 needs Buildah 1.44, Skopeo 1.23, Netavark and Aardvark 2.0.0, none packaged in Ubuntu 26.04, and upstream ships only `podman-remote` for Linux. Staying on 5.7.0, `acteble_edge` PR #2 gives Caddy the sockets of systemd (`acteble_edge-caddy.socket`, `Caddyfile.socket`), so Caddy sees the real client address and keeps the `acteble_edge` bridge and its aliases. `edge-deploy` copies `Caddyfile.socket` and installs the `.socket` unit into `~/.config/systemd/user`; it fails until `acteble_edge` PR #2 is merged. Not checked yet: a client from outside, HTTP/3 over UDP, binding 80/443 as the rootless user (`net.ipv4.ip_unprivileged_port_start`).

## Goal: actserve controls the whole VPS (owner, 2026-11-26)

Everything that runs on the VPS is deployed, observed and rolled back through an actserve verb; no
hand-run `ssh` for a reading. Measured gaps on 2026-11-26 (read-only, `podman ps` and `free -m`):

| On the VPS | Verb today | Gap |
|---|---|---|
| `acteble_cdn-minio`, `acteble_cdn-checkpoint` | `cdn-deploy`, `ps cdn`, `logs cdn` | none |
| `acteble_edge-caddy`, network `acteble_edge` | `edge-deploy`, `edge-status`, `edge-backup` | none (`ps edge`, `logs edge`: #53) |
| `acteble_api` stack (postgres, redis, minio, api) | `deploy`, `rollback`, `rotate`, `ps api`, `logs api` | not deployed yet on Podman; no `dev` instance |
| `actif-api` (up, 256 MiB, 1 cpu, `.kube` unit) | `actif-deploy NAME COMMIT [--dry-run]` (#60, ADR-139), `ps actif`, `logs actif` | built for real on the VPS never yet through the verb; unit and manifest ship in `Actif` `quadlet/` (Actif#5, open); the build needs 2 GiB of free memory (guard, exit 5) |
| `actedu` (`.kube`), `actindexer` (user unit) | `stacks`, `ps actedu\|actindexer`, `logs actedu\|actindexer` | no deploy verb yet |
| CPU, memory, disk of the server | `actserve resources NAME` | none |
| Host hardening, runtime | `harden`, `runtime`, `stacks` | none known |

Next slice: then the `prod`/`dev` instance argument for the API (VPS: 2 vCPU, 3.9 GiB RAM, no swap, 79 GB free;
measure with `resources` after the first real API deploy).

## Moving the VPS to another provider (ADR-139, proposed 2026-11-30)

Data: `volume-backup` and `volume-restore` are done (#58). Everything else is recreated by the deploy verbs. Left, in order: a rehearsal on the copy of the VPS planned for the load test (this is also what accepts ADR-139); a DNS cutover verb built on `dns-push FILE` (done 2026-12-25, ADR-187: a TOML zone file, diff computed in Rust, applied through the Cloudflare API) that will lower the TTL, freeze writes, restore, repoint, check, keep a way back); server creation stays manual until the provider is chosen. Postgres backup waits for the `acteble_api` stack to run on Podman.

## Capacity target: one million simultaneous users (owner, 2026-11-26)

The owner's requirement: the platform must carry one million users at the same time. The VPS
measured on 2026-11-26 (`actserve resources acteble`) cannot: 2 vCPU, 3.9 GiB RAM (about 3 GiB
available, no swap), 79 GB disk free. Memory is the first limit. This section holds the target and
the plan; the numbers below are ASSUMPTIONS to be corrected by the owner, not measurements.

**Target, to be confirmed.** "Simultaneous" is not defined yet. Working assumption until the owner
says otherwise: 1 000 000 users connected at once, each sending one request every 30 s on average,
which is about 33 000 requests per second at the API, plus long-lived connections (gRPC streams,
LiveKit). Static files and published artifacts go through the CDN stack, not the API.

**Plan, in order.**
1. Owner fixes the target: connected at once, requests per second per user, share served by the CDN.
2. Measure what ONE node holds. Load tools (open source, to be checked on their official pages
   before use): `oha` for HTTP, `ghz` for gRPC. The measure runs against a release image (the dev
   stack runs `cargo watch`, a debug build, which says nothing about production), on a machine with
   known resources, with `actserve resources` read before and after.
3. From the per-node figure, size the number of nodes and the split: stateless API nodes behind a
   load balancer, a replicated database, the CDN in front for static content.
4. Only then change the topology; the single-VPS layout of today stays until the figure is known.

**Not done:** no load test has been run, no node count has been decided, nothing was changed on the
VPS.

## Decision: Podman, Quadlet and Kubernetes (owner, 2026-11-27)

"Everything must be Podman, Quadlet and Kubernetes." Read as (owner chose "Quadlet `.kube` first"):

1. Now, on the single VPS: workloads stay Podman rootless under Quadlet. New workloads are described
   as Kubernetes YAML and started by Quadlet `.kube` units (`podman kube play`), so the same manifests
   can move to a cluster later. Existing `.container` units are not rewritten until a slice asks for it.
2. Later, when the capacity measure (section above) says more than one node is needed: a real
   Kubernetes cluster. Which distribution, how many nodes and where the control plane runs are NOT
   decided; a control plane on the current VPS (about 3 GiB available, no swap) has not been measured.
3. Nothing is published openly (owner, 2026-11-27): any image registry used must be private, checked
   before the first push (the `gh` token lacked `read:packages`, so GHCR package visibility was not read).

State on 2026-11-28 (corrects the first version of this note, which said no `.kube` unit existed: it
had only looked at this repository). `acteble_cdn` already runs MinIO and the checkpoint as Kubernetes
manifests started by Quadlet `.kube` units (`quadlet/acteble_cdn-minio.kube` and `-checkpoint.kube`,
acteble_cdn#5), and `cdn-deploy` (`src/domain/cdn.rs`, `CDN_FILES`) copies those `.kube` and `.yaml`
files and drops the `.container` units they replace. The publisher and geo-builder CDN units are still
`.container`. `deploy` (API), `edge-deploy` and `actif-api` still install `.container` units; the Docker
paths were removed from `acteble_edge` (acteble_edge#5), `acteble_cdn` (acteble_cdn#6) and the API
build workflow (acteble_api#39). Checked on the VPS 2026-11-30 (read only): `acteble_cdn-minio.kube`,
`acteble_cdn-checkpoint.kube`, `actif-api.kube`, `actedu.kube` and `acteble_edge-caddy.container` run
(the edge reads `Caddyfile.socket`); no Docker; the `acteble_api` stack is not deployed.

## Nothing project-specific in actserve (owner, 2026-12-25)

actserve runs operations for any project; data that belongs to one project (zone names, secret names, repository paths) lives in that project and is passed in. Done for the DNS verbs (ADR-187). The rest follows ADR-190 (acteble_docs, 2026-12-27): each stack gets a `deploy.toml` in its own repository, one-stack verbs take it as `VERB SERVER FILE`, multi-stack verbs read `stacks.toml` in the state root. Slice 1 done: `tests/no_project_data_tests.rs` fails when a source names Acteble outside `ALLOWED` (23 files on 2026-12-27) and when an allowed file no longer does, so the list only shrinks. Slice 2a done (2026-12-28): `domain/stack_manifest.rs` reads `deploy.toml` (unknown keys refused, `files` relative to the manifest); `actserve edge-deploy SERVER FILE [--dry-run]` takes every path, image and secret from it; the bootstrap reads `$ACTEBLE_EDGE_DIR/deploy.toml` until `stacks.toml` (slice 5); `ALLOWED` down to 20. Slice 2b-1 done (2026-12-28): `actserve edge-status SERVER FILE` reads the directory, secret and tmpfs path from the manifest; `EDGE_DIR`, `EDGE_SECRET`, `EDGE_ENV_PATH` are gone from `observe.rs`. Slice 2b-2 done (2026-12-28): optional manifest keys `service`, `network`, `backup_dir` (names checked against `[A-Za-z0-9_.-]`, `backup_dir` relative without `..`); `actserve edge-backup SERVER FILE [DIR]` saves `<name>-certs-<stamp>.tar.gz` from `systemd-<service>`, DIR defaulting to `$HOME/<backup_dir>`; `ALLOWED` down to 18. Slice 2b-3a done (2026-12-29): `actserve audit|edge-audit SERVER FILE` runs `edge_deploy::audit_command` of the manifest; the bootstrap's audit reads `$ACTEBLE_EDGE_DIR/deploy.toml` (`stack_wiring::edge_audit_command`; unreadable manifest = unreadable audit, ssh not run); `ALLOWED` down to 16. Slice 2b-3b done (2026-12-29): `actserve edge SERVER FILE [--dry-run]` checks `podman network exists <network>` and `<service>.service` from the manifest (`stacks::network_check|network_apply|unit_active`), and deploys that same manifest; `stacks`, `bootstrap`, `apply` read `$ACTEBLE_EDGE_DIR/deploy.toml`. Slice 2 is done. Slice 3a done (2026-12-29): `actserve cdn-deploy SERVER FILE [--dry-run]` copies the manifest's `files` to `remote_dir`, gives its `units` to Quadlet, then runs its new optional `start` script (relative to `remote_dir`, `[A-Za-z0-9_./-]`, no `..`) with the `.env` exported and the ghcr login done; the secret, the restart, the shared network and the opened prefixes now live in `acteble_cdn/deploy/start.sh`. Steps: prepare, copy, units, start (`network` and `geo` are gone). The bootstrap reads `$ACTEBLE_CDN_DIR/deploy.toml`; `ALLOWED` down to 13. Slice 3b done (2026-12-29): `actserve cdn-build-geo SERVER FILE [--stage S] [--dry-run]` runs the manifest's new optional `build` script (same rules as `start`): `start STAGE` with the `.env` exported and the ghcr login done, then `follow` attached (its exit code is the build's); the pull, the `geo-build` ConfigMap, the unit and the container name live in `acteble_cdn/deploy/geo-build.sh`. The stages and the signing-key check stay in actserve. Slice 3 is done; `ALLOWED` down to 12. Slice 4a done (2026-12-30): `actserve deploy SERVER FILE [--dry-run]` and `rollback SERVER FILE [TAG] [--dry-run]` take everything from the manifest; new optional key `required` (env keys, `[A-Z0-9_]+`) the `.env` must set before the server is touched. Steps: prepare, copy, units, restart (the restart runs the manifest's `start`; the secrets, pull and restarts live in `acteble_api/server/deploy/start.sh`, acteble_api PR #42). `rollback` tags `<image repository>:<tag>` as the manifest's image and restarts `<service>.service`. `rotate` deploys through the manifest (`rotate NAME TARGET` keeps reading `$ACTEBLE_API_DIR/deploy.toml` until 4b). `ALLOWED` down to 8. Next: slice 4b (rotate's database user and the rest of the api names), then Actif/actedu/actindexer with the end of `Stack`, host names.

