# actserve — état au 2026-12-28

## Manifeste de pile : `edge-deploy SERVER FILE` — 2026-12-28 (ADR-190 tranche 2a)

- `domain/stack_manifest.rs` : `StackManifest::load|parse` lit `deploy.toml` (`name`, `remote_dir`, `files`, `units`, `image`, `secret`, `env_path`) ; clé inconnue ou absente refusée en nommant le fichier ; `files` rendus absolus contre le dossier du manifeste.
- `actserve edge-deploy SERVER FILE [--dry-run]` : plus de `$ACTEBLE_EDGE_DIR` ni de valeur Acteble dans `edge_cli.rs`, `domain/edge_deploy.rs`, `application/edge_deploy_service.rs` (retirés d'`ALLOWED`, 20 restants). Manifeste illisible ou fichier manquant : sortie 1, rien ne tourne.
- Bootstrap (`ServiceStackDeploy`) : lit le manifeste à chaque démarrage edge ; `stack_wiring.rs` le cherche dans `$ACTEBLE_EDGE_DIR/deploy.toml` jusqu'à `stacks.toml` (tranche 5).
- 2026-12-30 : l'étape `binary` d'`edge-deploy` tire aussi, connectée à ghcr, chaque `Image=` des unités `.container` du manifeste : le serveur ne garde aucun identifiant de registre, et l'image privée de Caddy manquait au redémarrage (déploiement DNS-01 du 2026-12-29).
- 2b-1 : `actserve edge-status SERVER FILE` lit dossier, secret et chemin tmpfs dans le manifeste (validés par `with_remote_env`) ; constantes `EDGE_*` retirées d'`observe.rs` (qui reste dans `ALLOWED` pour `Stack`, tranche 5). Manifeste illisible : sortie 1, rien ne tourne.
- 2b-2 : clés facultatives `service`, `network`, `backup_dir` (noms vérifiés `[A-Za-z0-9_.-]`, sans `-` en tête ; `backup_dir` relatif sans `..`). `actserve edge-backup SERVER FILE [DIR]` : conteneur `systemd-<service>`, archive `<name>-certs-<stamp>.tar.gz` (avant : `acteble-edge-certs-…`), DIR par défaut `$HOME/<backup_dir>`. Sans `service` ou sans DIR ni `backup_dir` : sortie 1. Rouge vu (compilation) avant le code. `ALLOWED` : 18.
- 2b-3a (2026-12-29) : `actserve audit|edge-audit SERVER FILE` (manifeste illisible : sortie 2) ; `SshEdgeAudit::new(ssh, Result<commande, raison>)`, une raison donne un audit illisible sans lancer ssh ; le bootstrap prend la commande de `$ACTEBLE_EDGE_DIR/deploy.toml`. Rouge vu (compilation) avant le code. `ALLOWED` : 16.
- 4a (2026-12-30) : `actserve deploy SERVER FILE [--dry-run]` et `rollback SERVER FILE [TAG] [--dry-run]`. Clé optionnelle `required` (clés d'env `[A-Z0-9_]+`, défaut vide) : il en manque une dans le `.env`, refus avant tout appel au serveur. `DeployService::deploy(name, &StackManifest, dry)`, étapes `prepare`, `copy`, `units`, `restart` (le `start` du manifeste, comme le cdn) ; sans `start`, refus. `rollback_script` : dépôt = image sans son tag (port de registre gardé), unité `<service>.service` ; sans `service`, refus. Plus aucune constante Acteble dans `deploy.rs`, `api_podman.rs`, `deploy_service.rs`, `deploy_cli.rs`. `rotate` prend le manifeste ; `rotate NAME TARGET` lit `$ACTEBLE_API_DIR/deploy.toml` (4b). Le script vit dans `acteble_api/server/deploy/start.sh` (PR #42, non fusionnée) et crée les 22 secrets des unités (l'ancienne liste en avait 16). Rouge vu (compilation) avant le code.
- 3b (2026-12-29) : `actserve cdn-build-geo SERVER FILE [--stage S] [--dry-run]`. Clé optionnelle `build` (mêmes règles que `start`). `start` : `set -a && . <env_path> && set +a && sh '<remote_dir>/<build>' start <étape>` dans le login ghcr ; `follow` : `sh '<remote_dir>/<build>' follow` attaché au terminal. Sans `build`, refus avant tout appel, même en `--dry-run`. Le secret vient de `secret` du manifeste ; les étapes et la clé de signature restent dans actserve. Tranche 3 finie. Rouge vu (compilation) avant le code.
- 3a (2026-12-29) : `actserve cdn-deploy SERVER FILE [--dry-run]`. Le manifeste gagne la clé optionnelle `start` (script relatif à `remote_dir`, `[A-Za-z0-9_./-]`, sans `..`). Étapes : `prepare`, `copy` (les `files` vers `remote_dir`), `units` (comme l'edge), `start` (`set -a && . <env_path> && set +a && sh '<remote_dir>/<start>'`, dans le login ghcr, env en tmpfs puis effacé). Le Secret `acteble-cdn`, le redémarrage, le réseau `acteble_edge` et l'ouverture des préfixes sont dans `acteble_cdn/deploy/start.sh`. Sans `start`, refus avant tout appel. Le bootstrap lit `$ACTEBLE_CDN_DIR/deploy.toml`. `CDN_SECRET` et `CDN_ENV_PATH` restent dans `geo_build.rs` jusqu'à 3b. Rouge vu (compilation) avant le code.
- 2b-3b (2026-12-29) : `actserve edge SERVER FILE [--dry-run]` ; `StacksService::new(…, Result<StackManifest, String>)` prend réseau et unité Caddy du manifeste (`network`, `service` ; absents ou manifeste illisible : `edge network fail (<raison>)`, rien ne tourne). `stacks`, `bootstrap`, `apply` lisent `$ACTEBLE_EDGE_DIR/deploy.toml`. Les deux constantes réseau restent dans `cdn.rs` jusqu'à la tranche 3. Rouge vu (compilation) avant le code. Tranche 2 finie.

## Zone DNS en données : `dns-preview`, `dns-push` — 2026-12-25 (ADR-187, remplace ADR-185)

- `actserve dns-preview FILE` : écart entre un fichier de zone TOML et la zone servie, rien ne change ; sort 0 si identique, 3 s'il y a un écart.
- `actserve dns-push FILE [--allow-delete]` : montre l'écart, refuse (4) une suppression sans `--allow-delete`, puis applique (suppressions, mises à jour, créations). Sans écart, n'écrit rien. 2 : usage ou fichier invalide ; 1 : fournisseur ou secret en échec.
- Générique : le fichier donne la zone, le fournisseur (`cloudflare` seul) et le nom du secret actesskey du jeton (`token_secret`). actserve ne connaît aucune zone. Pour Acteble : `acteble_edge/dns/acteble.com.toml`.
- Domaine pur `domain/dns_zone.rs` (`plan`, normalisation : point final, casse, guillemets TXT, TTL auto si proxy) ; port `DnsZoneRecordsPort` ; adaptateur `CloudflareZone` (API v4, `reqwest` rustls, pages de 100, `$ACTSERVE_CLOUDFLARE_API`). Le jeton ne passe que dans l'en-tête `Authorization`. `DnsProviderPort` (mock) inchangé.
- Ajout 1 (2026-12-26) : `dnssec = true` (activé seulement sur une zone `active` ; `dns-push` affiche le DS à publier chez le registraire ; `false` refusé) et table `[settings]` générique (`/zones/{id}/settings/{clé}`, valeur en JSON). Rouge vu 7/9 (2 passaient trivialement), puis 13 + 19 verts. Aperçu réel : `ssl full -> strict`, `min_tls_version 1.0 -> 1.2`, DNSSEC en attente (zone `pending`).
- Liste `pages = [{ project, domain }]` (2026-12-28) : `dns-preview` montre `+ PAGES domaine -> projet` pour un domaine que le projet Pages du compte de la zone n'a pas ; `dns-push` le rattache (`POST /accounts/{compte}/pages/projects/{projet}/domains`, compte lu sur la zone). Le CNAME reste dans `records`. Ajout seulement : un domaine en trop n'est jamais détaché. Projet absent : code 1 avec le message de Cloudflare.
- Tests : 10 unitaires (`dns_zone`), 13 sur le binaire contre un faux Cloudflare (axum) dans `tests/cli_dns_tests.rs`. Rouge vu (23/23) avant le code.
- Dette notée : `edge_cli.rs` garde un chemin par défaut vers `acteble_edge` (propre à Acteble). *(payée le 2026-12-28, ADR-190 tranche 2a.)*

## Mergé le 2026-11-30

- #58 `volume-backup` / `volume-restore` (14:44 UTC) et #60 `actif-deploy` (15:35 UTC) sont sur `main` ; `actrepo` a réinstallé le binaire (`2550b916`). Source : `gh pr view`, sortie d'`actrepo pr merge`.
- Décision écrite : ADR-139 (`acteble_docs/docs/16-adr/adr-139-vps-move-volumes-and-actif-build.md`), **Proposé**, PR dans `acteble_docs` ; non accepté.
- `actif-deploy` attend `Actif` `quadlet/` (Actif#5, ouverte) ; rien de ces deux verbes n'a été lancé contre le VPS.
- Déménagement du VPS, ce qui reste (relevé du 2026-11-30) : création du serveur chez le nouveau fournisseur (manuelle), bascule DNS (aucun verbe), essai complet sur une copie du VPS. Sauvegarde PostgreSQL : sans objet tant que la pile `acteble_api` n'est pas déployée.

## Sauvegarde et restauration des volumes — 2026-11-30

- `actserve volume-backup NAME VOLUME [DIR]` : `podman volume export` en flux vers une archive locale 0600 (`~/Backups/actserve-volumes`). `actserve volume-restore NAME VOLUME ARCHIVE` : scp vers `~/.cache/actserve-restore` (0700), puis `podman volume import` ; refuse un volume utilisé par un conteneur en marche ou non vide ; l'archive distante est supprimée. Le nom du volume est validé (`[A-Za-z0-9][A-Za-z0-9_.-]*`) car il entre dans une commande shell distante.
- But : déplacer le VPS chez un autre fournisseur. Volumes à copier (VPS lu le 2026-11-30) : `acteble_cdn_minio_data`, `acteble_edge_caddy_data`, `acteble_edge_caddy_config` ; `acteble_cdn_geo_work` se reconstruit (`cdn-build-geo`). Ordre sur la nouvelle machine : `runtime`, `volume-restore`, puis les verbes de déploiement (les unités `.volume` font `podman volume create --ignore`).
- L'export lit le volume en marche : arrêter l'unité avant pour une copie cohérente.
- Source : `src/domain/backup.rs`, `src/application/volume_backup_service.rs`, `src/backup_cli.rs` ; test `tests/volume_backup_tests.rs` (ports simulés, syntaxe `sh -n` du script d'import). Non lancé contre le VPS.

## `actif-deploy` — 2026-11-30

- `actserve actif-deploy NAME COMMIT [--dry-run]` : garde mémoire (≥ 2048 MiB disponibles, sinon sortie 5, aucune compilation), répertoire de release, `git archive` du commit (fichiers suivis seulement), envoi, `podman build` sur le serveur (tag = commit), manifeste (`COMMIT` remplacé) et unité `.kube` installés depuis la même archive, redémarrage, puis `GET /health` depuis le réseau `acteble_edge` avec l'image elle-même. Arrêt au premier échec ; l'ancienne version n'est touchée qu'à `install`. Retour arrière : redéployer un commit antérieur (image et release restent).
- Dépend de `Actif` `quadlet/` (Actif#5, ouverte). Source : `src/domain/actif.rs`, `src/application/actif_deploy_service.rs`, `src/adapters/outbound/system/git_source_archive.rs` ; test `tests/actif_deploy_tests.rs`. Jamais lancé contre le VPS.
- Limite : un build Rust sur 3,9 GiB sans swap reste risqué ; le garde ne mesure que la mémoire libre avant. Alternative si cela échoue : image construite en CI et tirée de ghcr, comme les autres piles.

## Correctifs de sécurité de l'API — 2026-11-26 (PR #44, mergée)

- La porte HTTP écoute en loopback (`127.0.0.1`), n'a plus de CORS permissif et refuse toute requête portant `Origin` ou un `Host` non loopback. Source : `src/adapters/inbound/http/local_door.rs`, test `tests/api_local_door_tests.rs`.
- Un `Server` n'est plus sérialisé avec son mot de passe ou sa clé SSH (`register`, `get`, `list`). Source : `src/domain/server.rs`, test `tests/api_credentials_not_returned_tests.rs`.
- Les deux tests ont été écrits avant le code ; leur exécution complète est attendue de la CI (non vérifiée ici).

## Rôle

Orchestrateur Rust (Axum, architecture hexagonale) de l'administration de serveurs : serveurs, DNS, registrars, TLS (ACME), WireGuard, moteurs OpenTofu / Ansible / Crossplane, catalogue de recettes. Expose une API REST locale et une CLI d'administration VPS. Source : `README.md`, `src/{domain,application,ports,adapters}`.

## État vérifié (2026-11-21)

- `cargo test` : 79 tests passent, 0 échec (mesuré via `dotfiles heavy run`).
- `cargo clippy --all-targets -- -D warnings` : propre. Les 4 `too_many_arguments` sont levés : `CatalogItemSpec`, `AdminPackageSpec`, `OrchestrationPorts`, `Engines` remplacent les listes d'arguments (appelants et tests mis à jour).
- `cargo fmt --check` : propre, mais `cargo fmt` a reformaté ~60 fichiers qui dérivaient déjà : à isoler dans son propre commit.
- Programmes externes (2026-11-27) : ssh vient de `$ACTSERVE_SSH`, scp de `$ACTSERVE_SCP` (défaut `ssh` et `scp` sur le PATH). Plus aucune variable `DOTFILES_*` n'est lue ; les lignes ci-dessous qui en parlent sont de l'historique. Test : `tests/cli_tool_env_tests.rs`.
- PR #1 (refactor + fmt) ouverte : https://github.com/grosjeanbaptiste/actserve/pull/1
- Tranche 1 (branche `feat/server-status`) : `actserve status [NAME]` lit `$DOTFILES_STATE_ROOT/servers.txt` (défaut `~/machine`), sonde `ssh -o BatchMode=yes <cible> hostname` (`$DOTFILES_SSH`), affiche ok / unreachable / wrong-host, sort 0 seulement si tout est ok. 97 tests verts, clippy et fmt propres. Mesuré sur le VPS réel le 2026-11-21 : `acteble: ok`.
- Comparé à `dotfiles servers status` le 2026-11-21 : même verdict (`acteble` ok), format de ligne différent (`nom: ok` contre colonnes). Pas de mutation testing lancé.

## Podman à la place de Docker — 2026-11-25 (`cdn-build-geo`)

- Décision du propriétaire : option A, Podman rootless avec Quadlet partout. Source : état du VPS relevé en lecture seule (units `acteble_edge-caddy`, `acteble_cdn-minio`, `acteble_cdn-checkpoint`, `actif-api` actifs, `docker` absent) et message de la session `remove-docker-from-vps`.
- `cdn-build-geo` ne lance plus que `podman` : `podman login ghcr.io` (`domain/podman.rs::ghcr_wrapped`), secret `acteble_cdn_manifest_signing_key` créé depuis l'env sur tmpfs (valeur sur stdin), `podman pull`, `podman run -d --name acteble-geo-build` avec `--secret` pour les trois valeurs, puis `podman logs -f`, `podman wait`, `podman rm`. Mêmes limites que l'unité Quadlet `acteble_cdn-geo-builder.container` (réseau `acteble_cdn`, `--cap-drop ALL`, 2800 Mo, `nofile` 262144, volume `acteble_cdn_geo_work`).
- Partage : `ps`, `logs`, `edge-status`, `edge-audit` sont sur la branche `feat/podman-ps-audit` de la session `remove-docker-from-vps`. Plan et ordre dans `ROADMAP.md`. *(périmé : mergé dans #39 ; `ps` et `logs` prennent aussi `edge`, #53.)*
- Preuve : suite 492 verts, clippy `-D warnings` et fmt propres, mutants 17 testés, 0 survivant. Rien lancé sur le VPS réel ni sur le magasin de secrets. Les scripts sont vérifiés par les tests de chaîne ; leur exécution réelle sous Podman n'est pas essayée.

## Un seul wrapper ghcr Podman — 2026-11-25

`domain/deploy.rs::ghcr_podman_wrapped` (PR #35) et `domain/podman.rs::ghcr_wrapped` (PR #34) faisaient le même travail. Il ne reste que `podman::ghcr_wrapped` ; `cdn_deploy_service` l'utilise, et son test d'égalité exacte est dans `tests/podman_domain_tests.rs`. Suite 498 verts, clippy et fmt propres. `deploy::ghcr_wrapped` (Docker) reste pour `deploy`, `rollback` et `edge-deploy` jusqu'à leur portage.

## Podman : `edge-deploy` — 2026-11-25

Cinq items : `prepare`, `copy` (`Caddyfile`, `sites/`, `quadlet/` de `ACTEBLE_EDGE_DIR`), `units` (copie dans `~/.config/containers/systemd`), `binary` (`podman pull/create/cp/rm` sous `podman::ghcr_wrapped`), `start` (`install -m 600` du `.env` tmpfs vers `/opt/acteble/edge/.env`, lu par `EnvironmentFile=` de l'unité, puis `./edge up --runtime podman`). Le binaire `edge` du VPS ne connaît `--runtime podman` qu'après la fusion de `acteble_edge` `feat/podman-runtime` et la reconstruction de son image : avant, `start` échoue bruyamment. Choix : actserve ne génère pas `sites-enabled` (responsabilité de `edge`). Non lancé sur le VPS (go du propriétaire requis).

## Podman : `edge-backup` — 2026-11-25

- `BACKUP_SCRIPT` (`src/domain/backup.rs`) trouve le conteneur `systemd-acteble_edge-caddy` par `podman ps -q --filter name=^systemd-acteble_edge-caddy$` (échec s'il n'y en a pas), lit son volume `/data` en lecture seule par `podman run --rm --volumes-from "$c":ro --entrypoint tar` avec l'image donnée par `podman inspect`, et écrit un tar gzip sur stdout. Aucune commande Docker. Source des noms : message de la session `remove-docker-from-vps` et unité `acteble_edge-caddy.container`.
- Preuve : suite 495 verts, clippy `-D warnings` et fmt propres. Pas de mutant dans le diff (une constante). Rouge vu : 4 tests échouaient sur l'ancien script. Non lancé sur le VPS réel : `edge-backup` lit les clés privées des certificats, il reste au propriétaire de donner le go.

## Retrait de `UnportedStackDeploy` — 2026-11-25

Fichier, module et test retirés (`unported_stack_deploy.rs`, `unported_deploy_tests.rs`). Recherche des appelants : seuls `mod.rs`, son test et ces docs le citaient ; `stack_wiring.rs` utilise `ServiceStackDeploy`. Les mentions plus bas dans ce fichier sont historiques.

## Tranche 7a faite — 2026-11-25 (`cdn-build-geo`)

- `actserve cdn-build-geo NAME [--stage S] [--dry-run]` : `src/domain/geo_build.rs`, `src/application/geo_build_service.rs`, `src/geo_build_cli.rs`. Tests : `geo_build_domain_tests` (9), `geo_build_service_tests` (15), `cli_cdn_build_geo_tests` (10).
- Parité avec `cmd_cdn_build_geo` : mêmes commandes distantes (`compose --profile tools pull geo_builder`, `run -d --name acteble-geo-build`, `docker logs -f`, `docker wait`, `docker rm`), env sur le tmpfs `/dev/shm/acteble-cdn.env` retiré avant le suivi. Écarts voulus : le nom du serveur est obligatoire ; le hostname est vérifié d'abord (autre hôte : code 3) ; la clé de signature est contrôlée avec les deux secrets avant tout appel serveur ; pas d'option `-n` ni `--help` (seulement `--dry-run`) ; un build tué par signal est un échec ; le dry-run ne lit aucun secret.
- Preuve : suite 483 verts avant ajout du cas `--wat`, clippy `-D warnings` et fmt propres, mutants 32 testés, 0 survivant (un survivant tué par un test d'usage). Rien lancé sur le VPS réel ni sur le magasin de secrets.
- Reste de la tranche 7 : `cdn-publish-geo` (7b).

## Tranche 6 faite — 2026-11-25 (`edge-audit`)

- `actserve edge-audit NAME` est le verbe `acteble edge-audit` : même service que `audit` (`run_audit(verb, name)`), l'usage nomme le verbe tapé. Source : `src/fleet_cli.rs`, `src/main.rs`, `tests/cli_edge_audit_tests.rs` (6 tests).
- Parité avec `cmd_edge_audit` (bash) : même commande distante (`cd /opt/acteble/edge && sudo -n ./edge audit`). Écarts voulus : le nom du serveur est obligatoire (le bash visait `$SSH_HOST`) ; le hostname est vérifié avant (autre hôte : code 1, aucun audit lancé) ; codes 0/1/3 au lieu du code ssh brut.
- Preuve : suite 449 verts, clippy `-D warnings` et fmt propres, mutants 4 testés (3 pris, 1 non viable). Rien lancé sur le VPS réel.

## Tranche 5b faite — 2026-11-25 (`rotate`)

- `actserve rotate NAME jwt|postgres|minio|all [--dry-run] [--yes]` : un run réel exige `--yes` (sinon code 1, rien lancé). Ordre : hôte vérifié (refusé : code 3) ; utilisateur de base valide (`$ACTEBLE_DB_USER`, défaut `acteble_prod`) ; deploy à blanc (fichiers API présents) ; lecture des deux secrets (ghcr, `acteble-api-prod`) ; tirage des valeurs (`/dev/urandom`, jamais de repli plus faible) ; si postgres : `ALTER USER` via psql sur stdin avec `ON_ERROR_STOP` (secret intact et rien déployé si ça échoue) ; `actesskey kv-set acteble-api-prod` ; `machine autocommit` ; redéploiement. Tailles : jwt base64 de 64 octets, postgres hex de 32, minio user hex de 12, minio mot de passe hex de 32.
- Écarts avec `acteble-rotate.sh`, tous volontaires : le mot de passe passe par stdin et non par la ligne de commande ssh ; psql avec `ON_ERROR_STOP` (sans lui, une erreur SQL sur stdin sortirait en 0) ; fichiers locaux et secrets contrôlés avant le changement de la base ; une persistance échouée est signalée (code 1) mais n'empêche pas le redéploiement, car la base et le secret ont déjà changé ; aucune valeur affichée, les erreurs masquent les nouvelles valeurs (`***`) ; `--yes` explicite au lieu d'une question interactive.
- Nouveaux : `domain/encoding.rs`, `domain/rotate.rs`, ports `random`, `secret_writer`, `state_persist`, adaptateurs `OsRandom`, `ActesskeySecretWriter`, `MachineStatePersist`, `application/rotate_service.rs`, `rotate_cli.rs`. Faux ssh/scp/actesskey/machine seulement ; jamais lancé sur le VPS réel ni sur le vrai magasin de secrets.
- Mutants : 106 testés en 4 parties, 0 survivant (un survivant sur `BrokenPipe` tué par un test). Dette payée le 2026-11-25 : `describe` n'existe plus que dans `item_runner.rs` (cinq copies identiques retirées : deploy, caddy_deploy, cdn_deploy, edge_deploy, fleet_status).
- Reste : `edge-audit` autonome (6), `cdn-publish-geo` / `cdn-build-geo` (7), délégation depuis dotfiles puis retrait (8).

## Tranche 5a faite — 2026-11-24 (`edge-backup`)

- `actserve edge-backup NAME [DIR]` : vérifie l'hôte (refusé : code 3, rien téléchargé), puis exécute sur le serveur le script qui trouve le conteneur Caddy du projet `acteble_edge`, lit son volume `/data` en lecture seule et écrit une archive `tar.gz` sur stdout ; elle est écrite octet pour octet dans `DIR/acteble-edge-certs-AAAAMMJJTHHMMSS.tar.gz` (`DIR` par défaut `~/Backups/acteble-edge`). Fichier 0600, dossier créé ou resserré à 0700, jamais d'écrasement, aucun fichier laissé si le transfert échoue (code 1, « transfer failed, nothing saved »).
- Nouveaux : `domain/backup.rs`, `ports/outbound/remote_download.rs` + `SshRemoteDownload`, `application/edge_backup_service.rs`, `backup_cli.rs`. Faux ssh seulement (cible `fake-target.invalid`) ; jamais lancé sur le VPS réel. Le `SKILL.md` de dépôt est remis à jour (il désignait encore dotfiles pour les tranches 2 à 4).
- Reste : `rotate` (5b, demande un port d'écriture de secrets), `edge-audit` autonome (6), `cdn-publish-geo` / `cdn-build-geo` (7), délégation depuis dotfiles (8).

## Tranche 4d-4 faite — 2026-11-24 (vrai `StackDeployPort`)

- `bootstrap`, `apply`, `edge` et `stacks` démarrent maintenant l'edge et le cdn : `ServiceStackDeploy` (`application/stack_deployer.rs`) appelle `EdgeDeployService::deploy_verified` et `CdnDeployService::deploy_verified` (même déploiement que `edge-deploy` / `cdn-deploy`, sur une cible dont l'hôte est déjà vérifié par `StacksService`). Un échec d'étape, un secret verrouillé ou un fichier local manquant (`ACTEBLE_EDGE_DIR`, `ACTEBLE_CDN_DIR`) sortent en `Unavailable` avec le nom de l'étape ; toute autre pile (`api`) est refusée en nommant `actserve deploy`. Câblage CLI : `stack_wiring.rs`. `UnportedStackDeploy` n'est plus utilisé (conservé, à retirer dans une PR à part).
- Incident de test (même jour) : en passant au vrai port, `cli_stacks_tests` a lancé le vrai `scp` (le test ne fixait ni `DOTFILES_SCP` ni les dossiers locaux, et la cible `api.acteble` résout vers le vrai VPS via `~/.ssh/config`) : une copie réelle vers `/opt/acteble/edge/` a très probablement eu lieu, sans redémarrage de l'edge. Non vérifié côté serveur (lecture refusée par le classifieur). Correctif : `cli_stacks_tests` et `cli_bootstrap_tests` fixent `DOTFILES_SCP` et `ACTSERVE_ACTESSKEY` sur `/usr/bin/false`, des dossiers locaux inexistants, et une cible `fake-target.invalid`. Règle : un test du binaire ne doit atteindre ni scp, ni actesskey, ni un nom de `~/.ssh/config`.

## Tranche 4d-3 faite — 2026-11-24 (`edge-deploy`)

- `actserve edge-deploy NAME [--dry-run]` : valide que `Caddyfile`, `compose.yml` et `sites/` existent dans `$ACTEBLE_EDGE_DIR` (défaut `~/Source/Acteble/acteble_edge`), lit `ghcr-read-packages` et `acteble-edge-prod` AVANT de toucher au serveur, puis : `mkdir -p /opt/acteble/edge`, copie, binaire `/edge` sorti de `ghcr.io/acteble/acteble_edge:latest` (login ghcr déconnecté toujours, conteneur temporaire supprimé toujours, aucun socket monté), puis `./edge up --env-file` avec l'env en tmpfs supprimé quoi qu'il arrive. Arrêt au premier échec ; `--dry-run` ne lit aucun secret et n'exécute rien.
- `ScpRemoteCopy` passe maintenant `-r` (un dossier est copié en entier) ; les tests des tranches 4c et 4d restent verts.
- Nouveaux : `domain/edge_deploy.rs`, `application/edge_deploy_service.rs`, `edge_cli.rs`. Faux ssh, scp et actesskey seulement ; jamais lancé sur le VPS réel. Les trois commandes de 4d existent ; reste le vrai `StackDeployPort` (pour que `bootstrap` démarre l'edge et le cdn), puis la délégation depuis dotfiles.

## `cdn-deploy` en Podman + Quadlet — 2026-11-25

- Remplace `compose.yml` : valide les 7 fichiers `quadlet/*` et `quadlet/minio-health.sh` de `$ACTEBLE_CDN_DIR`, les copie (unités dans `~/.config/containers/systemd`, script dans `/opt/acteble/cdn`), puis `systemctl --user daemon-reload` et le réseau `acteble_edge` (démarré par son unité s'il manque). L'étape `start` fait `podman login ghcr.io` (déconnexion toujours), `podman pull`, crée les secrets Podman (`acteble_cdn_*`) depuis l'env en tmpfs (la clé de signature seulement si elle est présente), puis `systemctl --user restart` de MinIO et du checkpoint. L'étape `geo` utilise `podman run`. Les étapes et leurs noms ne changent pas.
- Jamais lancé sur le VPS réel. `cdn_publisher` et `geo_builder` sont copiés mais pas démarrés par ce déploiement. `ghcr_wrapped` (Docker) reste pour `deploy`, `edge-deploy` et `geo-build`, pas encore migrés. *(périmé : plus aucun script Docker dans `src` depuis #56, 2026-11-28.)*

## Tranche 4d-2 faite — 2026-11-24 (`cdn-deploy`)

- `actserve cdn-deploy NAME [--dry-run]` : valide que `compose.yml` existe dans `$ACTEBLE_CDN_DIR` (défaut `~/Source/Acteble/acteble_cdn`), lit les secrets `ghcr-read-packages` et `acteble-cdn-prod` AVANT de toucher au serveur, puis : `mkdir -p /opt/acteble/cdn`, copie par scp, réseau `acteble_edge` créé seulement s'il manque (un échec de création n'est plus masqué, contrairement au bash), `pull` puis `up -d --remove-orphans` avec login ghcr (déconnexion toujours) et env en tmpfs, puis ouverture du préfixe `geo/` en lecture anonyme par un client mc jetable en lecture seule (10 essais). L'env est écrit puis supprimé pour chacune des deux étapes. Arrêt au premier échec ; `--dry-run` ne lit aucun secret et n'exécute rien.
- Nouveaux : `domain/cdn.rs`, `application/cdn_deploy_service.rs`, `cdn_cli.rs`. Faux ssh, scp et actesskey seulement ; jamais lancé sur le VPS réel. Reste de 4d : `edge-deploy`, `StackDeployPort` réel.

## Tranche 4d-1 faite — 2026-11-24 (`deploy-caddy`)

- `actserve deploy-caddy NAME [--dry-run]` : lit le `Caddyfile` de `origin/main` du dépôt `$ACTEBLE_API_DIR` (jamais l'arbre de travail ; `git` = `$ACTSERVE_GIT`, défaut `git`), lit le secret `acteble-api-prod` avant de toucher au serveur, sauvegarde le Caddyfile distant en `.bak`, écrit le nouveau en `.new` puis le déplace (un fichier à moitié écrit ne remplace jamais le vivant), recharge Caddy avec l'env en tmpfs (supprimé quoi qu'il arrive) ; si Caddy refuse, restaure la sauvegarde et sort en 1. `--dry-run` ne lance ni git, ni secret, ni ssh.
- Nouveaux : `domain/caddy.rs`, `ports/outbound/caddyfile_source.rs` + `GitCaddyfileSource`, `application/caddy_deploy_service.rs`, `caddy_cli.rs`. Plus sûr que le bash : pas de fichier temporaire local, et un hôte refusé arrête tout (code 3).
- Faux ssh, git et actesskey seulement ; jamais lancé sur le VPS réel. Reste de 4d : `cdn-deploy`, `edge-deploy`, `StackDeployPort` réel.

## Tranche 4c faite — 2026-11-24 (`deploy`, `rollback` de l'API)

- `actserve deploy NAME [--dry-run]` : valide d'abord que les 4 fichiers (`docker-compose*.yml`, `Caddyfile`) existent dans `$ACTEBLE_API_DIR` (défaut `~/Source/Acteble/acteble_api`), lit les secrets `ghcr-read-packages` et `acteble-api-prod` AVANT de toucher au serveur, copie par scp (`$DOTFILES_SCP`), puis redémarre : env en tmpfs (supprimé quoi qu'il arrive), `docker login` ghcr avec le jeton sur stdin et `logout` toujours, `image tag :previous`, `pull`, `up -d`, `prune`. Arrêt au premier échec ; `--dry-run` ne lit aucun secret et n'exécute rien. *(périmé : `deploy` est sur Podman Quadlet, sans `docker login` ni `docker compose` ; `src` n'a plus de commande Docker depuis #56.)*
- `actserve rollback NAME [TAG] [--dry-run]` : redémarre sur `previous` (déjà sur le serveur) ou tire le tag demandé (`[A-Za-z0-9_.-]`, validé). Mêmes garanties.
- Nouveaux : `domain/deploy.rs`, `ports/outbound/remote_copy.rs` + `ScpRemoteCopy`, `application/deploy_service.rs`, `deploy_cli.rs` ; `remote_env` gagne `with_remote_env_value` (valeur déjà lue, stdin pour la commande).
- Faux ssh, scp et actesskey seulement ; jamais lancé sur le VPS réel (le propriétaire doit donner son accord). Reste de la tranche 4 (4d) : `deploy-caddy` (depuis `origin/main`, sauvegarde et restauration du Caddyfile), `cdn-deploy`, `edge-deploy`.

## Tranche 4b faite — 2026-11-23 (socle des secrets, `edge-status`)

- `actserve edge-status NAME` : lit le secret `acteble-edge-prod` avec `actesskey get` (`$ACTSERVE_ACTESSKEY`, défaut `actesskey`), l'envoie sur stdin vers `/dev/shm/acteble-edge.env` (umask 077), lance `./edge status --env-file …`, puis supprime le fichier même si la commande échoue ; un fichier non supprimé ou non écrit est une erreur, jamais un silence. Hôte refusé avant la lecture du secret (code 3).
- Socle réutilisé par les déploiements : `domain/secret.rs` (`SecretValue` qui s'affiche `***`, noms et chemins tmpfs validés), `SecretStorePort` + `ActesskeySecretStore` (UTF-8 strict, valeur jamais dans une erreur), `application/remote_env.rs` (`with_remote_env`), `EdgeStatusService`.
- Faux ssh et faux actesskey seulement. Reste de la tranche 4 : `deploy`, `deploy-caddy`, `cdn-deploy`, `edge-deploy` (copie de fichiers par scp, login ghcr avec `ghcr-read-packages`), `rollback`.

## Tranche 4a faite — 2026-11-23

- `actserve ps NAME api|cdn` (`docker compose ps` dans `/opt/acteble/<stack>`) et `actserve logs NAME api|cdn [SERVICE]` (suit les 100 dernières lignes sur le terminal via `ssh -t` ; défaut `api` / `cdn_checkpoint`). Remplacent `acteble status|logs|cdn-status|cdn-logs`. Plus strict que le bash : refus si l'hôte n'est pas celui attendu (code 3) ; nom de service validé (`[A-Za-z0-9_.-]`) car interpolé dans un shell. Codes : celui de la commande distante, 3 hôte refusé, 2 nom inconnu ou usage, 1 pile ou service refusé. *(périmé : `ps` et `logs` utilisent `podman ps` et `journalctl --user`, et prennent `api|cdn|edge`.)*
- Nouveaux : `domain/observe.rs`, `application/observe_service.rs`, `ports/outbound/remote_terminal.rs`, `adapters/outbound/system/ssh_terminal.rs`, `observe_cli.rs`.
- Faux ssh seulement. Reste de la tranche 4 : `edge-status` (a besoin du secret `acteble-edge-prod`, donc d'un port secrets vers actesskey), `deploy`, `deploy-caddy`, `cdn-deploy`, `edge-deploy`, `rollback`.

## Tranche 3d faite — 2026-11-23 (tranche 3 complète)

- `actserve bootstrap NAME [--dry-run]` et `apply NAME` : valide tous les fichiers déclarés avant le premier appel distant (mieux que le bash), puis reach, harden, runtime, edge, stacks, audit ; arrêt au premier échec ; code 0 seulement si l'audit est conforme ; `--dry-run` n'applique rien et n'audite pas. `BootstrapService` compose les services des tranches 3a-3c.
- Limite connue : démarrer Caddy ou cdn attend la tranche 4 (`StackDeployPort`) ; un serveur à démarrer échoue en le disant.
- Faux ssh seulement ; jamais lancé sur le VPS réel. Mutants tous attrapés (un timeout sur la branche `main`).
- Suite : dotfiles délègue `servers audit`/`bootstrap`/`apply` à actserve, puis retire la commande (PR séparées, recherche des appelants) ; tranche 4 (deploy, rollback, logs).

## Tranche 3c faite — 2026-11-23

- `actserve edge NAME [--dry-run]` (réseau `acteble_edge`, Caddy) et `actserve stacks NAME [--dry-run]` (`stacks.txt` : cdn, actif, actedu, actindexer run ou held, chacun contrôlé par ses unités utilisateur ; api held seulement, sans contrôle). Seul cdn est démarré par le bootstrap ; une application arrêtée échoue en nommant son déploiement à un commit. Les contrôles et la création du réseau sont portés. Démarrer Caddy ou cdn = le déploiement, tranche 4 : `UnportedStackDeploy` ne démarre rien et échoue en le disant (`StackDeployPort` est le point d'accroche de la tranche 4). Aucun passage par `dotfiles`.
- Faux ssh seulement ; jamais lancé sur le VPS réel. Mutants tous attrapés (timeouts sur les branches de `main`).
- Reste de la tranche 3 : composition `bootstrap`/`apply` (reach, harden, runtime, edge, stacks, audit ; 0 seulement si l'audit passe).

## Tranche 3b faite — 2026-11-23

- `actserve runtime NAME [--dry-run]` : hôte vérifié, `dirs.txt` (chemins absolus sans `..`, propriétaires valides) validé avant tout appel distant, puis podman (installé par apt), dirs. Plus d'item Docker ni `logs` (2026-11-25) : les services sont des unités Quadlet rootless qui journalisent dans le journal. Moteur commun check-puis-apply : `application/item_runner.rs`, partagé avec `harden`.
- Faux ssh seulement ; jamais lancé sur le VPS réel. Mutants tous attrapés (un timeout sur la branche `main`).
- Reste : edge, stacks, composition `bootstrap`/`apply`.

## Tranche 3a faite — 2026-11-23

- `actserve harden NAME [--dry-run]` : hôte vérifié d'abord (refus code 3), données déclarées (`servers/<name>/sshd.conf`, `ports.txt` avec 22/tcp) validées avant tout appel distant, puis reach, sshd (ControlMaster, `sshd -t`, reload, preuve par connexion neuve, rollback), ufw, fail2ban, upgrades. Chaque étape : contrôle puis application seulement si le contrôle échoue ; arrêt au premier échec. Codes 0 / 1 / 2 / 3.
- Testé avec de faux ssh uniquement ; jamais lancé sur le VPS réel (go du propriétaire requis). Mutants : tous attrapés (un timeout sur la branche `main`).
- Reste de la tranche 3 : runtime, edge, stacks, composition `bootstrap`/`apply`.

## Tranche 2 faite — 2026-11-23

- `actserve audit NAME` : contrôle du hostname puis `edge audit` en ssh avec sudo ; sortie 0 conforme, 1 écart ou autre hôte, 3 illisible, 2 nom inconnu ou absent. Tests : `tests/fleet_audit_tests.rs`, `tests/cli_audit_tests.rs` (binaire réel, ssh remplacé). Mutation : aucun survivant (2 timeouts = le binaire démarrerait le serveur HTTP si une branche de `main` disparaissait).
- PR #7 (`wrong-host` nomme l'attendu) et #8 (`--` avant la cible ssh, réponse nettoyée) mergées.
- Décision du propriétaire (2026-11-23) : plus rien pour les serveurs ne passe par `dotfiles` ; voir `ROADMAP.md`.

## Direction (owner, 2026-11-21)

actserve doit reprendre toute l'administration du VPS et de son réseau que `dotfiles` assure. Inventaire et tranches : `ROADMAP.md`. Frontière (owner) : actserve administre le fonctionnement, actparc répertorie qui contient quoi.

## Responsabilités (2026-11-21, propriétaire, dites en session)

- actserve administre le fonctionnement des hôtes distants (status, audit, bootstrap, deploy, rotate, backup) ; actparc répertorie qui contient quoi et fournit l'inventaire des serveurs.
- actserve reprend aussi la supervision des services à la demande de `services.txt` (démarrage, arrêt, logs), Baba ADR-045 acceptée le 2026-11-21 ; aucun code déplacé, tranche à planifier dans `ROADMAP.md`. À vérifier : le port d'exécution convient-il à des processus locaux ?
- actserve n'installe pas de logiciel : actinstall le fait, sur demande d'actparc.
- Pour se connecter à un compte, actserve demande le identifiant à actesskey au moment du besoin et ne le garde pas. En attendant actesskey : `dotfiles secret get`.

## À faire

1. Merge de la PR #1 (propriétaire), puis PR de la tranche 1.
2. Faire appeler `actserve status` par `dotfiles servers status` ; brancher l'inventaire sur actparc.
3. Tranche 2 : `audit`.

## Décisions

- 2026-11-18 — renommage servai → actserve (commit 1b1339d).

## Podman : `deploy`, `rollback`, `rotate` (api) — 2026-11-25

- `actserve deploy NAME` : items `prepare` (`mkdir` de `/opt/acteble/api` et du dossier des unités de l'utilisateur), `copy` (les 10 fichiers de `server/quadlet` de `ACTEBLE_API_DIR` vers `~/.config/containers/systemd`), `restart` (sous `podman::ghcr_wrapped`, avec l'env prod sur le tmpfs : `podman tag` de `:latest` en `:previous`, `podman pull`, 16 secrets Podman par `podman secret create --replace` (valeur sur stdin), `api.env` des réglages en 0600, `daemon-reload`, `start` des unités postgres, redis, minio et pg-backup, `restart` de l'API). Un item `secrets` échoue avant tout appel serveur si l'env `acteble-api-prod` manque d'une clé requise (liste dans `domain/api_podman.rs`).
- `actserve rollback NAME [TAG]` : `podman tag :TAG :latest` (après `podman pull` si TAG n'est pas `previous`), puis `restart` de l'API. Seul le jeton ghcr est lu.
- `rotate` redéploie par `deploy` ; ses tests suivent.
- Choix : le script lit l'env avec `sed`, jamais en le sourçant (une valeur comme `PLAY_INTEGRITY_SA_JSON` contient espaces, guillemets et `;`). Les 16 secrets sont tous requis, y compris ceux que Compose laissait optionnels (`REVENUECAT_SECRET_API_KEY`, `PLAY_INTEGRITY_SA_JSON`, `AGE_ATTESTATION_SIGNING_KEY`, `CDN_TOKEN_SECRET`) : les unités les référencent par `Secret=`, et un secret Podman vide n'est pas vérifié.
- Non vérifié : les unités viennent de `acteble_api` `feat/podman-quadlet` (non fusionnée) ; leurs tests bats parlent de Podman « rootful », alors qu'actserve suppose l'utilisateur ssh sans sudo (`systemctl --user`). Rien lancé sur le VPS. Le helper `outcome` vit dans `item_runner.rs` (la copie d'`edge_deploy_service` est retirée ; `cdn_deploy_service` et `caddy_deploy_service` gardent la leur).
- Preuve : suite 520 verts, clippy `-D warnings` et fmt propres, mutants 44 testés, 1 survivant (garde de guillemets de `value`) tué par `only_a_matching_pair_of_quotes_is_removed`.

## 2026-11-28 — plus de Docker

`deploy-caddy` est supprimé (le Caddy est celui d'`acteble_edge`, servi par `edge-deploy`). Les dépôts d'administration `compose` deviennent `podman-kube` (`podman kube play --replace pod.yaml`). `rotate` passe par `podman exec` sur `systemd-acteble_api-postgres`. Plus aucune référence Docker hors URL tierces `linuxserver/docker-*` et tests de garde.

## 2026-11-30 — CDN : publisher et geo-builder en `.kube`

`cdn-deploy` copie maintenant `acteble_cdn-publisher` et `acteble_cdn-geo-builder` en `.kube` + `.yaml` (plus de `.container`, supprimés de l'hôte). `start_script` ajoute `manifest_signing_key` au Secret `acteble-cdn` (seulement si la clé est non vide) et pose `containers.conf.d/acteble-cdn.conf` (`default_ulimits nofile=262144`) : un Pod n'a pas de `ulimit`, vérifié avec podman 6.2.1. `cdn-build-geo` n'appelle plus `podman run` : il écrit la ConfigMap `geo-build` (`GEO_STAGE`) puis démarre `acteble_cdn-geo-builder.service`; `follow` lit le code de sortie dans `podman events`, car le service finit à 0 quoi que fasse le conteneur. À faire : `acteble_content/publish.yml` doit écrire la ConfigMap `publish` (`/opt/acteble/cdn/publish-config.yaml`) au lieu de `publish.env`. Jamais lancé sur le VPS réel.
