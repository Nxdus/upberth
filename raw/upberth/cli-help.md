# Upberth cli help

- **Source:** https://github.com/Nxdus/upberth/blob/09185162edc9a6e4c2ed7d7db0b51016f7f9dbbc/crates/upberth-cli/src/main.rs
- **Collected:** 2026-12-26
- **Published:** Unknown
- **Repository path:** crates/upberth-cli/src/main.rs (lines 101–124, verbatim excerpt)

```rust
fn print_help() {
    println!(
        "upberth {} — CLI for the Upberth Server Manager\n\n\
         ENVIRONMENT:\n\
         \tUPBERTH_URL           Control Plane base URL (default: http://127.0.0.1:8080)\n\
         \tUPBERTH_API_KEY       Workspace API key (ub_pat_...)\n\
         \tUPBERTH_RELEASE_REPO  GitHub repo for self-update (default: Nxdus/upberth)\n\n\
         COMMANDS:\n\
         \thealth                                 Check Control Plane health\n\
         \twhoami                                 Show version and connected agents\n\
         \tnodes                                  List workspace nodes\n\
         \tapps                                   List workspace applications\n\
         \tdeploy <app_id>                        Trigger a deployment\n\
         \trollback <app_id> <deployment_id>      Roll back to a retained release\n\
         \tlogs <deployment_id>                   Fetch deployment logs\n\
         \tself-update [--check] [--version vX]   Update the `upberth` CLI binary\n\
         \tupdate status                          Show Head & Agent update status\n\
         \tupdate check                           Check GitHub Releases for a newer version\n\
         \tupdate head [--version vX]             Trigger Head update via updater sidecar\n\
         \tupdate agents [--version vX]           Trigger rolling update for online agents",
        env!("CARGO_PKG_VERSION")
    );
}
```
