use actserve::domain::errors::DomainError;
use actserve::domain::stacks::{
    DeclaredStack, Stack, StackMode, network_apply, network_check, parse_stacks, unit_active,
};

fn problem(text: &str) -> String {
    match parse_stacks("stacks.txt", text).unwrap_err() {
        DomainError::ValidationError(m) => m,
        other => panic!("{other:?}"),
    }
}

fn stack(stack: Stack, mode: StackMode) -> DeclaredStack {
    DeclaredStack { stack, mode }
}

#[test]
fn stacks_keep_file_order_and_skip_comments_blank_lines_and_padding() {
    let got = parse_stacks("stacks.txt", "# c\n\n cdn|run \napi|held\n").unwrap();
    assert_eq!(
        got,
        [
            stack(Stack::Cdn, StackMode::Run),
            stack(Stack::Api, StackMode::Held)
        ]
    );
}

#[test]
fn an_empty_file_declares_no_stack() {
    assert_eq!(parse_stacks("stacks.txt", "# none\n").unwrap(), []);
}

#[test]
fn api_can_only_be_held_and_the_reason_is_given() {
    let m = problem("api|run\n");
    assert!(m.contains("stacks.txt:1:") && m.contains("held"), "{m}");
}

#[test]
fn unknown_names_unknown_modes_and_missing_modes_are_reported_in_one_pass() {
    let m = problem("cdn|run\nedge|run\ncdn|now\ncdn\n|run\nCDN|run\n");
    for n in [2, 3, 4, 5, 6] {
        assert!(m.contains(&format!("stacks.txt:{n}:")), "line {n} in {m}");
    }
    assert!(!m.contains("stacks.txt:1:"), "{m}");
    assert!(m.contains("the edge is step 4"), "{m}");
}

#[test]
fn the_commands_go_through_podman_and_the_user_systemd_units() {
    assert_eq!(
        network_check("demo_edge"),
        "podman network exists demo_edge"
    );
    assert_eq!(
        network_apply("demo_edge"),
        "systemctl --user start demo_edge-network.service"
    );
    assert_eq!(
        unit_active("demo_edge-caddy"),
        "systemctl --user is-active --quiet demo_edge-caddy.service"
    );
}

#[test]
fn the_applications_are_stacks_that_may_run_or_be_held() {
    let got = parse_stacks("stacks.txt", "actif|run\nactedu|run\nactindexer|held\n").unwrap();
    assert_eq!(
        got,
        [
            stack(Stack::Actif, StackMode::Run),
            stack(Stack::Actedu, StackMode::Run),
            stack(Stack::Actindexer, StackMode::Held),
        ]
    );
}

#[test]
fn each_stack_has_its_name_and_the_check_of_its_user_units() {
    let active = |unit: &str| format!("systemctl --user is-active --quiet {unit}.service");
    let cases = [
        (
            Stack::Cdn,
            "cdn",
            Some(format!(
                "{} && {}",
                active("acteble_cdn-minio"),
                active("acteble_cdn-checkpoint")
            )),
        ),
        (Stack::Api, "api", None),
        (Stack::Actif, "actif", Some(active("actif-api"))),
        (Stack::Actedu, "actedu", Some(active("actedu"))),
        (Stack::Actindexer, "actindexer", Some(active("actindexer"))),
    ];
    for (s, name, check) in cases {
        assert_eq!(s.name(), name);
        assert_eq!(s.running_check().map(str::to_owned), check, "{name}");
    }
}
