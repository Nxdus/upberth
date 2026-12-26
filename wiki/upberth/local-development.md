# เริ่มพัฒนา Upberth ในเครื่อง

**Updated:** 2026-12-26\
**Sources:** Upberth README (Unknown); Development Compose (Unknown); Windows dev script (Unknown); Upberth CI (Unknown); Upberth Server (Unknown); Upberth Dashboard (Unknown)\
**Raw:** [README](../../raw/upberth/project-readme.md); [Dev Compose](../../raw/upberth/development-compose.md); [Windows dev script](../../raw/upberth/windows-development.md); [CI workflow](../../raw/upberth/continuous-integration.md); [Server startup](../../raw/upberth/server-startup.md); [Dashboard API proxy](../../raw/upberth/web-api-proxy.md)

ติดตั้ง Rust 1.85+, Bun 1.2+ และ Docker ตามรายการใน README ซึ่งระบุ Node 22+ เป็นทางเลือกสำหรับเว็บ คำสั่งด้านล่างและสคริปต์ PowerShell ใช้ Bun

## Windows

เริ่มจาก root ของ repository ติดตั้ง dependencies ของเว็บ แล้วรัน dev script

```powershell
Push-Location apps/web
bun install
Pop-Location
.\scripts\dev.ps1
```

สคริปต์เปิด PostgreSQL ตั้ง `DATABASE_URL` รอให้ Server พร้อม แล้วเปิด Agent กับ Dashboard ใช้ `-DbOnly` เมื่อต้องการเฉพาะ PostgreSQL หรือใช้ `-NoAgent` และ `-NoWeb` เพื่อข้ามบริการที่ต้องการรันเอง เมื่อกด Ctrl+C โปรเซสแอปจะหยุด ส่วน PostgreSQL container จะยังทำงานอยู่

## รันแต่ละบริการแยกกัน

สำหรับ smoke test ให้เปิด Control Plane ด้วย `cargo run -p upberth-server` โดยไม่ตั้ง `DATABASE_URL` ข้อมูลในโหมดนี้อยู่ในหน่วยความจำ หากต้องการให้ข้อมูลคงอยู่ ให้เปิด dev database จาก root ของ repository แล้วรัน Server ใน shell เดียวกับที่ตั้งตัวแปร

```bash
docker compose -f docker-compose.dev.yml up -d
export DATABASE_URL=postgres://upberth:upberth_dev_password@127.0.0.1:5434/upberth
cargo run -p upberth-server
```

Compose ใช้ `5434` เป็นพอร์ตบนเครื่องโดยค่าเริ่มต้น หากตั้ง `UPBERTH_DEV_PG_PORT` ให้ใช้พอร์ตเดียวกันใน `DATABASE_URL` ด้วย

รัน Agent ในอีก shell จาก root ของ repository

```bash
UPBERTH_SERVER_URL=ws://127.0.0.1:8080/agent/ws \
UPBERTH_NODE_NAME=local-dev \
UPBERTH_AGENT_TOKEN=dev-bootstrap-token \
cargo run -p upberth-agent
```

จาก root ของ repository เปิดอีก shell สำหรับเว็บ

```bash
cd apps/web
bun install
bun run dev
```

เปิด `http://localhost:3000` สำหรับ Dashboard และ `http://127.0.0.1:8080/health` สำหรับ Control Plane หากรันเว็บกับ API คนละที่ ให้ตั้ง `UPBERTH_API_URL` ใน environment ของเว็บ

## ชุดตรวจที่ใช้ใน CI

รัน `cargo clippy --workspace --all-targets -- -D warnings` และ `cargo test --workspace` จาก root สำหรับ Rust ส่วนใน `apps/web` ใช้ `bun install --frozen-lockfile` แล้วตามด้วย `bun run typecheck`, `bun run lint` และ `bun run build`

## See Also

- [ภาพรวมและสถาปัตยกรรม](architecture.md)
- [ติดตั้งแบบ Self-host และเพิ่ม Node](self-hosting.md)
