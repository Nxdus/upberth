# Deploy แอปและ Rollback

**Updated:** 2026-12-26\
**Sources:** Upberth Architecture Specification (Unknown); Upberth Product Roadmap (Unknown); Agent deployer (Unknown); Upberth Server router (Unknown); Upberth CLI (Unknown)\
**Raw:** [Architecture Specification](../../raw/upberth/architecture-specification.md); [Roadmap](../../raw/upberth/product-roadmap.md); [Agent deployer](../../raw/upberth/agent-deployer.md); [Server router](../../raw/upberth/server-router.md); [CLI help](../../raw/upberth/cli-help.md)

เริ่มจาก Node ที่เชื่อมต่อแล้ว สร้างโปรเจกต์และแอปใน workspace เลือก Node ปลายทาง แล้วตั้งค่าตามวิธี deploy ที่ใช้

| วิธี | สิ่งที่ Agent ทำ |
| --- | --- |
| Dockerfile | Clone repository, build image ด้วย Dockerfile ที่กำหนด แล้วเปิด container ใหม่ |
| Prebuilt image | ดึง image จาก registry เมื่อจำเป็น แล้วเปิด container จาก image นั้น |
| Compose | Clone repository และรัน `docker compose up` ในชื่อ Compose project ที่กำหนด จากนั้น reconcile เส้นทาง Caddy เมื่อมี route |

## ติดตามการ deploy

1. ตรวจค่า build และ runtime environment, พอร์ต และ route ของแอปก่อนกด deploy ใช้ pre-deploy diff เพื่อตรวจการเปลี่ยนแปลงจาก release ที่ใช้อยู่
2. Trigger ผ่าน Dashboard, CLI หรือ GitHub push webhook ที่ตั้งไว้ แล้วดู build log และสถานะ deployment เมื่ออยากตรวจจาก API ให้ใช้ `GET /api/v1/deployments/{id}/logs` หรือเติม `/stream` สำหรับ SSE
3. สำหรับ Dockerfile และ prebuilt image ตัว Agent เปิด container ใหม่ที่พอร์ต local แบบสุ่ม ถ้ากำหนด healthcheck path ระบบจะรอ HTTP 2xx ก่อนพยายามปรับ upstream ของ Caddy จากนั้นจึง drain และหยุด container เดิม โดยเก็บ image เดิมไว้สำหรับ rollback
4. ถ้าแอปมีปัญหาหลัง deploy ให้เลือก release เดิมที่ยังมี image อยู่สำหรับ rollback หรือใช้ `upberth rollback <app_id> <deployment_id>` ตั้ง `UPBERTH_URL` และ `UPBERTH_API_KEY` สำหรับ CLI ก่อนสั่งงาน

> **Status: Disputed**
> Architecture Specification อธิบายการสลับทราฟฟิกแบบ zero downtime เป็นลำดับทั่วไป ส่วน Agent ปัจจุบันใช้ healthcheck path ที่ตั้งไว้กับ Dockerfile และ prebuilt image และเส้นทาง Compose ใช้ `docker compose up` แล้วจึง reconcile route โดยไม่มี healthcheck gate แบบเดียวกัน นอกจากนี้ Agent บันทึกความล้มเหลวของการ reconcile Caddy เป็น warning และยังเดินหน้าถึงขั้น drain ได้ จึงควรอ่าน log ของ Caddy ควบคู่กับสถานะ deployment เมื่อทราฟฟิกเข้าผิดปลายทาง

## See Also

- [ภาพรวมและสถาปัตยกรรม](architecture.md)
- [ติดตั้งแบบ Self-host และเพิ่ม Node](self-hosting.md)
- [ดูแลระบบและอัปเดต](operations.md)
