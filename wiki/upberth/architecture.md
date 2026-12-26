# ภาพรวมและสถาปัตยกรรม Upberth

**Updated:** 2026-12-26\
**Sources:** Upberth README (Unknown); Upberth Architecture Specification (Unknown); Cargo workspace (Unknown); Upberth Server (Unknown); Upberth Dashboard (Unknown)\
**Raw:** [README](../../raw/upberth/project-readme.md); [Architecture Specification](../../raw/upberth/architecture-specification.md); [Cargo workspace](../../raw/upberth/cargo-workspace.md); [Server startup](../../raw/upberth/server-startup.md); [Server configuration](../../raw/upberth/server-configuration.md); [Agent WebSocket](../../raw/upberth/agent-websocket.md); [Node enrollment](../../raw/upberth/node-enrollment.md); [Dashboard API proxy](../../raw/upberth/web-api-proxy.md)

Upberth เป็นระบบโอเพนซอร์สสำหรับจัดการเซิร์ฟเวอร์และ deploy แอปที่โฮสต์เองได้ **Head** คือเครื่องหรือชุดบริการที่รัน Control Plane และ Dashboard ส่วน **Node** คือเครื่องปลายทางที่รัน Agent และ workload ของแอป

```mermaid
flowchart LR
    Browser[Browser] --> Dashboard[Next.js Dashboard]
    Dashboard --> Server[Control Plane]
    Server --> DB[(PostgreSQL)]
    Agent[Node Agent] <-->|Outbound WebSocket initiated by Agent| Server
    Agent --> Docker[Docker / Compose]
    Agent --> Caddy[Caddy Admin API]
    Caddy --> App[Application container]
```

| ส่วนประกอบ | หน้าที่ |
| --- | --- |
| `crates/upberth-server` | Rust Control Plane ใช้ Axum สำหรับ HTTP และ WebSocket ใช้ SQLx เชื่อม PostgreSQL และรัน migration ตอนเริ่มระบบ |
| `crates/upberth-agent` | เชื่อมออกจาก Node เข้า Head ส่ง heartbeat และ metrics รับงาน deploy และจัดการ Docker กับ Caddy |
| `crates/upberth-protocol` | กำหนดชนิดข้อความที่ Control Plane และ Agent ส่งให้กัน |
| `apps/web` | Next.js Dashboard ส่งคำขอผ่าน `/api/upberth/*` ไปยัง `/api/v1/*` ของ Control Plane และส่งต่อ SSE สำหรับข้อมูลแบบสตรีม |
| `crates/upberth-cli` | คำสั่งสำหรับระบบอัตโนมัติ เช่น deploy, rollback และอ่าน log |
| `crates/upberth-updater` | คอมโพเนนต์อัปเดต Head ที่รวมอยู่ในแพ็กเกจตัวติดตั้ง |

Workspace เป็นขอบเขตสำหรับจัดกลุ่มทรัพยากรและสิทธิ์ของทีม เช่น nodes, projects และ deployments ส่วน PostgreSQL เก็บข้อมูลของ Control Plane เมื่อกำหนด `DATABASE_URL` หากไม่กำหนด ตัว Server จะเริ่มด้วย storage แบบ in-memory สำหรับการพัฒนา

## การเชื่อมต่อ Node

Agent เป็นฝ่ายเปิด WebSocket ไปที่ `/agent/ws` หลัง enroll สำเร็จ Control Plane ส่ง node credential และ URL สำหรับ WebSocket กลับมา URL นี้สร้างจาก `UPBERTH_PUBLIC_URL` โดยแปลง `https://` เป็น `wss://` หรือ `http://` เป็น `ws://`

> **Status: Disputed**
> Architecture Specification ระบุว่า enrollment แลก CSR เป็น client certificate ที่ CA ของ Control Plane ลงนาม และอธิบาย mTLS เป็นรูปแบบ production ส่วน handler ปัจจุบันออก node token และรับ certificate หรือ fingerprint เพื่อผูกกับ Node ได้ ตัวตรวจ WebSocket ใช้ fingerprint ที่ได้รับจาก headers และค่าตั้ง `UPBERTH_MTLS_REQUIRED` เป็น `false` โดยค่าเริ่มต้นของ Server ให้ใช้พฤติกรรมในซอร์สนี้เป็นหลักเมื่อเทียบกับภาพออกแบบเดิม

## See Also

- [เริ่มพัฒนาในเครื่อง](local-development.md)
- [ติดตั้งแบบ Self-host และเพิ่ม Node](self-hosting.md)
- [Deploy แอปและ Rollback](application-deployment.md)
