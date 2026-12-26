# ติดตั้ง Upberth แบบ Self-host และเพิ่ม Node

**Updated:** 2026-12-26\
**Sources:** Upberth README (Unknown); Repository Compose (Unknown); Production environment example (Unknown); Head Compose (Unknown); Head installers (Unknown); Node enrollment handler (Unknown)\
**Raw:** [README](../../raw/upberth/project-readme.md); [Repository Compose](../../raw/upberth/repository-compose.md); [Production environment example](../../raw/upberth/production-environment-example.md); [Head Compose](../../raw/upberth/head-compose.md); [Shell installer](../../raw/upberth/head-installer-shell.md); [PowerShell installer](../../raw/upberth/head-installer-powershell.md); [Node enrollment](../../raw/upberth/node-enrollment.md)

## เลือกวิธีติดตั้ง Head

| วิธี | ขั้นตอนและองค์ประกอบ |
| --- | --- |
| ตัวติดตั้ง | ใช้ `deploy/install-head.sh` บน Linux/macOS หรือ `deploy/install-head.ps1` บน Windows ตามคำสั่งใน [README ต้นฉบับ](../../README.md) ตัวติดตั้งใช้ `deploy/docker-compose.head.yml` เป็นแม่แบบ มี `postgres`, `server`, `web` และ `updater` และดึง image สำเร็จรูป |
| Build จาก checkout | คัดลอก `.env.production.example` เป็น `.env` กรอกค่าจริง แล้วรัน `docker compose up -d --build` ที่ root ชุดนี้ใช้ `docker-compose.yml` ซึ่งประกอบด้วย `postgres`, `server` และ `web` |

## ค่าใน `.env` ที่มีผลต่อการติดตั้ง

| ค่า | ใช้สำหรับ |
| --- | --- |
| `POSTGRES_PASSWORD` | รหัสผ่าน PostgreSQL ที่ Compose ใช้สร้างค่า `DATABASE_URL` สำหรับ Server |
| `UPBERTH_MASTER_KEY` | คีย์ของ Control Plane สำหรับข้อมูลลับ |
| `UPBERTH_AGENT_TOKEN` | Bootstrap token ของ Server ส่วน Node ที่ผ่าน enrollment จะได้รับ token ประจำ Node |
| `UPBERTH_PUBLIC_URL` | URL ของ Control Plane ที่ Node เข้าถึงได้จริง ใช้สร้างคำสั่งติดตั้ง Agent และ WebSocket URL |
| `UPBERTH_SECURE_COOKIES` | เปิดใช้ secure cookies เมื่อให้ผู้ใช้เข้า Dashboard ผ่าน HTTPS |

Compose ใน repository เปิด API ที่พอร์ต `8080` และ Dashboard ที่พอร์ต `3000` ส่วนไฟล์สำหรับตัวติดตั้ง Head ให้เปลี่ยนพอร์ตฝั่งเครื่องได้ด้วย `UPBERTH_API_PORT` และ `UPBERTH_WEB_PORT`

## เพิ่ม Node จาก Dashboard

1. เปิด **Nodes → Enroll Node** เพื่อสร้าง token อายุ 15 นาที
2. คัดลอกคำสั่งให้ตรงกับเครื่องเป้าหมาย ตัวเลือกใน Dashboard มี shell, PowerShell และ Docker
3. รันคำสั่งบน Node แล้วกลับมาดูสถานะ Node ใน Dashboard

ถ้า Node เปิดสคริปต์ติดตั้งหรือเชื่อมต่อไม่ได้ ให้ตรวจว่า `UPBERTH_PUBLIC_URL` ชี้ถึง Control Plane จากเครื่องนั้น เพราะ Server ใช้ค่านี้สร้างทั้ง URL ของสคริปต์และ WebSocket หาก token หมดอายุหรือถูกใช้ไปแล้ว ให้สร้าง token ใหม่จาก Dashboard

## See Also

- [ภาพรวมและสถาปัตยกรรม](architecture.md)
- [Deploy แอปและ Rollback](application-deployment.md)
- [ดูแลระบบและอัปเดต](operations.md)
