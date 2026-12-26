# Redesign delivery

| Phase | Delivered |
| --- | --- |
| 0 Baseline | Post-sign-in captures at 1440×900 and 390×844 in Light and Dark, regression fixtures and CI browser artifacts |
| 1 Foundation | Base Lyra page headers, grouped sidebar, legacy URLs and workspace-scoped frontend state |
| 2 Core Experience | Needs attention, Project search and filters, separate release states and exact deployment links |
| 3 Deployment | Guided application creation, deploy review, filtered history, cursor pagination and shareable release details |
| 4 Infrastructure | Node health information, project-aware Services, explicit credential reveal and backup restore review |
| 5 Monitoring | Shareable monitoring selections, Alerts detail, active/resolved lifecycle and workspace-scoped evaluation |
| 6 Management | Responsive Settings navigation, domain draft protection, sign-in and shareable onboarding steps |
| 7 Advanced | Keyboard workspace search, explicit Service Links in Canvas, action confirmation and responsive verification |

## Verification

- CI runs the Next.js production build, lint and Playwright regression suite. See the `web-browser-tests` artifact for screenshots, failed-test traces if present, and the Overview-to-log timing sample.
- The baseline and final browser suites use the same seeded scenario for the Overview-to-log measurement. Both need one selection when the failed release is latest. The new older-release scenario also takes one selection and verifies the exact ID through reload and browser history. These are smoke measurements using a fixture server.
- Hallmark App Screen render checks ran on Overview and the Project Canvas at five captures per route. The audited scope returned zero errors after adjusting input contrast and improving the mobile menu trigger. It reported the decorative vertical divider and the desktop sidebar width spacer under its geometry check. Both are intentional non-interactive layout elements.
- The final browser suite includes a 320px Dark Mode run with reduced motion, keyboard focus and dialog checks, and an explicit workspace-switch isolation test. It runs against fixtures. Rust tests and PostgreSQL migration and query preparation checks cover the changed backend contracts separately.

## Behavior and boundaries

- Workspace search covers routes and resources available in the active workspace's loaded data. Canvas requests service links only when opened and limits concurrent requests.
- The creation wizard reuses the existing Template picker. Deployment comparison reports supported saved configuration and environment key changes. Log replay retains the control plane's historical limit.
- Domain draft confirmation covers Settings section changes and sidebar links and uses the browser's navigation warning for document unload. Other settings forms keep their own save or confirmation behavior.
- Monitoring includes sample-count selection and distinguishes when node telemetry is unavailable. Legacy alert events stay historical.
