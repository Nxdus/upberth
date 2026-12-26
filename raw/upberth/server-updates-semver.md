# Upberth server updates SemVer logic

- **Source:** https://github.com/Nxdus/upberth/blob/6c96b18f03fc403358ac1b86c30f776d36fd51fd/crates/upberth-server/src/updates.rs
- **Collected:** 2026-12-26
- **Published:** Unknown
- **Repository path:** crates/upberth-server/src/updates.rs (lines 29–71 and 1676–1750, verbatim excerpts)

```rust
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct SemVer {
    pub major: u64,
    pub minor: u64,
    pub patch: u64,
    pub prerelease: bool,
}

impl SemVer {
    pub fn parse(raw: &str) -> Option<Self> {
        let cleaned = raw.trim().trim_start_matches('v').trim_start_matches('V');
        let (core, pre) = match cleaned.split_once('-') {
            Some((c, p)) => (c, !p.is_empty()),
            None => (cleaned, false),
        };
        let core = core.split_once('+').map(|(c, _)| c).unwrap_or(core);
        let mut parts = core.split('.');
        let major = parts.next()?.parse::<u64>().ok()?;
        let minor = parts.next()?.parse::<u64>().ok()?;
        let patch = parts.next()?.parse::<u64>().ok()?;
        if parts.next().is_some() {
            return None;
        }
        Some(Self {
            major,
            minor,
            patch,
            prerelease: pre,
        })
    }

    pub fn is_newer_than(&self, current: &Self) -> bool {
        match (self.major, self.minor, self.patch).cmp(&(current.major, current.minor, current.patch))
        {
            std::cmp::Ordering::Greater => true,
            std::cmp::Ordering::Less => false,
            std::cmp::Ordering::Equal => current.prerelease && !self.prerelease,
        }
    }

    pub fn is_major_bump_from(&self, current: &Self) -> bool {
        self.major > current.major
    }
}
```

```rust
            let Some(latest_ver) = settings.latest_version.clone() else {
                continue;
            };
            let current_ver = env!("CARGO_PKG_VERSION");
            let head_outdated = compute_update_available(current_ver, Some(&latest_ver));

            let allowed_bump = match (SemVer::parse(current_ver), SemVer::parse(&latest_ver)) {
                (Some(cur), Some(lat)) => settings.allow_major_updates || !lat.is_major_bump_from(&cur),
                _ => false,
            };

            if settings.auto_update_head && head_outdated && allowed_bump {
                let updater = query_updater_sidecar(&state).await;
                if updater.connected && !updater.busy {
                    info!(from = %current_ver, to = %latest_ver, "Triggering scheduled Head auto-update");
                    if let Err((_, err)) =
                        trigger_head_update_internal(&state, latest_ver, "auto", None, false).await
                    {
                        warn!(error = %err, "Scheduled Head auto-update failed to dispatch");
                    }
                }
                // Wait until Head is updated before auto-updating agents.
                continue;
            }

            if settings.auto_update_agents && !head_outdated {
                let nodes = state.list_nodes().await;
                let outdated_ids: Vec<Uuid> = nodes
                    .into_iter()
                    .filter(|n| {
                        n.status == NodeStatus::Online
                            && compute_update_available(&n.agent_version, Some(current_ver))
                            && match (SemVer::parse(&n.agent_version), SemVer::parse(current_ver)) {
                                (Some(cur), Some(lat)) => {
                                    settings.allow_major_updates || !lat.is_major_bump_from(&cur)
                                }
                                _ => false,
                            }
                    })
                    .map(|n| n.node_id)
                    .collect();

                if !outdated_ids.is_empty() {
                    info!(count = outdated_ids.len(), target = %current_ver, "Triggering scheduled rolling agent auto-update");
                    spawn_rolling_agent_updates(
                        state.clone(),
                        outdated_ids,
                        current_ver.to_string(),
                        "auto".into(),
                        None,
                    );
                }
            }
```

```rust
    #[test]
    fn parses_and_compares_semver() {
        let a = SemVer::parse("v0.1.1").unwrap();
        let b = SemVer::parse("0.1.2").unwrap();
        let c = SemVer::parse("0.2.0").unwrap();
        let d = SemVer::parse("1.0.0").unwrap();
        assert!(b.is_newer_than(&a));
        assert!(!a.is_newer_than(&b));
        assert!(!c.is_major_bump_from(&a));
        assert!(d.is_major_bump_from(&a));
        assert!(SemVer::parse("0.1.1").unwrap().is_newer_than(&SemVer::parse("0.1.1-rc.1").unwrap()));
    }
```
