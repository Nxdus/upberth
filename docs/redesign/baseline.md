# Phase 0 baseline

The Chromium suite captures the app after the dashboard loads with a synthetic Control Plane session. It covers 11 views at 1440×900 and 390×844 in light and dark modes. GitHub CI stores all 44 screenshots under the `web-browser-tests` artifact. The test data contains no production sessions or credentials.

Run locally from `apps/web` with `bun install --frozen-lockfile`, `bun x playwright install chromium`, then `bun run test:e2e`. Screenshots and measurements are written under `test-results/`. For production-mode comparison, build first and run the suite with `CI=true`.

| Flow | Observed before redesign |
| --- | --- |
| Overview → failing app | One click opens the app and the latest release. The fixture's latest release is the failed one, so the test reaches the expected log. The app link carries no release ID and the scenario does not prove an older release opens correctly. The suite writes elapsed wall time to `baseline-measurement.json`. |
| Overview with historical alert | The alert count appears next to the heading while the dated event is below node and service information. |
| Application on mobile | The app title shows Failed even though another release is running. Several app tabs begin off-screen. |
| Open creation form | One click on New Application from the Project works. Direct `?create_app=1` did not open the form during the development-mode capture. Verify this entry separately when changing navigation. |
| Reload an Environment tab | `?tab=env` restores the selected tab in Chromium. |

These browser checks run the real Next.js UI and its proxied API requests against fixtures. Production auth, roles, Rust behavior and deployment mutations still need integration scenarios in the phases that change those flows.
