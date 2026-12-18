use std::env;

#[derive(Debug, PartialEq, Eq)]
enum Command {
    Health,
    Whoami,
    Nodes,
    Apps,
    Deploy { app_id: String },
    Rollback { app_id: String, deployment_id: String },
    Logs { deployment_id: String },
    Help,
}

fn parse_args<I: IntoIterator<Item = String>>(args: I) -> Result<Command, String> {
    let items: Vec<String> = args.into_iter().skip(1).collect();
    match items.first().map(String::as_str) {
        None | Some("-h") | Some("--help") | Some("help") => Ok(Command::Help),
        Some("health") => Ok(Command::Health),
        Some("whoami") => Ok(Command::Whoami),
        Some("nodes") => Ok(Command::Nodes),
        Some("apps") => Ok(Command::Apps),
        Some("deploy") => {
            let app_id = items
                .get(1)
                .cloned()
                .ok_or_else(|| "Usage: upberth deploy <app_id>".to_string())?;
            Ok(Command::Deploy { app_id })
        }
        Some("rollback") => {
            let app_id = items
                .get(1)
                .cloned()
                .ok_or_else(|| "Usage: upberth rollback <app_id> <deployment_id>".to_string())?;
            let deployment_id = items
                .get(2)
                .cloned()
                .ok_or_else(|| "Usage: upberth rollback <app_id> <deployment_id>".to_string())?;
            Ok(Command::Rollback {
                app_id,
                deployment_id,
            })
        }
        Some("logs") => {
            let deployment_id = items
                .get(1)
                .cloned()
                .ok_or_else(|| "Usage: upberth logs <deployment_id>".to_string())?;
            Ok(Command::Logs { deployment_id })
        }
        Some(other) => Err(format!("Unknown command `{other}`. Run `upberth --help`.")),
    }
}

fn print_help() {
    println!(
        "upberth {} — CLI for the Upberth Server Manager\n\n\
         ENVIRONMENT:\n\
         \tUPBERTH_URL       Control Plane base URL (default: http://127.0.0.1:8080)\n\
         \tUPBERTH_API_KEY   Workspace API key (ub_pat_...)\n\n\
         COMMANDS:\n\
         \thealth                                 Check Control Plane health\n\
         \twhoami                                 Show version and connected agents\n\
         \tnodes                                  List workspace nodes\n\
         \tapps                                   List workspace applications\n\
         \tdeploy <app_id>                        Trigger a deployment\n\
         \trollback <app_id> <deployment_id>      Roll back to a retained release\n\
         \tlogs <deployment_id>                   Fetch deployment logs",
        env!("CARGO_PKG_VERSION")
    );
}

#[tokio::main]
async fn main() {
    let cmd = match parse_args(env::args()) {
        Ok(c) => c,
        Err(msg) => {
            eprintln!("error: {msg}");
            std::process::exit(2);
        }
    };

    if matches!(cmd, Command::Help) {
        print_help();
        return;
    }

    let base_url = env::var("UPBERTH_URL")
        .unwrap_or_else(|_| "http://127.0.0.1:8080".into())
        .trim_end_matches('/')
        .to_string();
    let api_key = env::var("UPBERTH_API_KEY").ok().filter(|s| !s.is_empty());

    let client = reqwest::Client::new();
    let (method, path) = match cmd {
        Command::Health => (reqwest::Method::GET, "/health".to_string()),
        Command::Whoami => (reqwest::Method::GET, "/api/v1/system/version".to_string()),
        Command::Nodes => (reqwest::Method::GET, "/api/v1/workspace/nodes".to_string()),
        Command::Apps => (reqwest::Method::GET, "/api/v1/applications".to_string()),
        Command::Deploy { app_id } => (
            reqwest::Method::POST,
            format!("/api/v1/applications/{app_id}/deploy"),
        ),
        Command::Rollback {
            app_id,
            deployment_id,
        } => (
            reqwest::Method::POST,
            format!("/api/v1/applications/{app_id}/deployments/{deployment_id}/rollback"),
        ),
        Command::Logs { deployment_id } => (
            reqwest::Method::GET,
            format!("/api/v1/deployments/{deployment_id}/logs"),
        ),
        Command::Help => unreachable!(),
    };

    let mut req = client.request(method, format!("{base_url}{path}"));
    if let Some(key) = api_key {
        req = req.bearer_auth(key);
    }

    match req.send().await {
        Ok(resp) => {
            let status = resp.status();
            let text = resp.text().await.unwrap_or_default();
            if let Ok(json) = serde_json::from_str::<serde_json::Value>(&text) {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&json).unwrap_or(text)
                );
            } else {
                println!("{text}");
            }
            if !status.is_success() {
                std::process::exit(1);
            }
        }
        Err(err) => {
            eprintln!("error: failed to reach {base_url}: {err}");
            std::process::exit(1);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_cli_subcommands() {
        assert_eq!(
            parse_args(["upberth".into(), "health".into()]).unwrap(),
            Command::Health
        );
        assert_eq!(
            parse_args(["upberth".into(), "deploy".into(), "app-123".into()]).unwrap(),
            Command::Deploy {
                app_id: "app-123".into()
            }
        );
        assert_eq!(
            parse_args([
                "upberth".into(),
                "rollback".into(),
                "app-1".into(),
                "dep-2".into()
            ])
            .unwrap(),
            Command::Rollback {
                app_id: "app-1".into(),
                deployment_id: "dep-2".into()
            }
        );
        assert!(parse_args(["upberth".into(), "deploy".into()]).is_err());
    }
}
