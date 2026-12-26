# ดูแลระบบ Upberth และอัปเดต Head

**Updated:** 2026-12-26\
**Sources:** Upberth Product Roadmap (Unknown); Upberth Server router (Unknown); Upberth Server updates (Unknown); Upberth CLI (Unknown); Head Compose (Unknown); Head updater (Unknown); Windows dev script (Unknown)\
**Raw:** [Roadmap](../../raw/upberth/product-roadmap.md); [Server router](../../raw/upberth/server-router.md); [Server updates SemVer](../../raw/upberth/server-updates-semver.md); [CLI help](../../raw/upberth/cli-help.md); [Head Compose](../../raw/upberth/head-compose.md); [Head updater](../../raw/upberth/head-updater.md); [Windows dev script](../../raw/upberth/windows-development.md); [Dashboard API proxy](../../raw/upberth/web-api-proxy.md); [Node enrollment](../../raw/upberth/node-enrollment.md)

## ตรวจเมื่อระบบมีปัญหา

| อาการ | จุดที่ตรวจ |
| --- | --- |
| Dashboard ติดต่อ Control Plane ไม่ได้ | เรียก `/health` ของ Control Plane และตรวจ `UPBERTH_API_URL` ของบริการเว็บ ถ้าใช้ PostgreSQL ให้ตรวจค่า `database` ในผลลัพธ์ ซึ่ง dev script รอให้เป็น `connected` |
| Node แสดงว่า offline | ดูสถานะจาก Nodes หรือ CLI `upberth nodes` แล้วตรวจ URL ของ Head ที่ Agent ใช้เชื่อมต่อ |
| แอป deploy ไม่ผ่าน | เปิด deployment log หรือใช้ `upberth logs <deployment_id>` เพื่อดูว่าหยุดที่ build, healthcheck หรือ route |
| CPU, RAM หรือพื้นที่ดิสก์ผิดปกติ | ดูประวัติ node metrics และ alert events ในระบบ หากเกิดจาก Docker image หรือ build cache ให้ตรวจ cleanup policy หรือคำสั่ง prune ของ Node |
| ต้องตรวจย้อนหลังว่าใครทำอะไร | ใช้ audit log ของ workspace ส่งออกได้ทาง `/api/v1/audit-logs/export` |

## Backup ของแอปและ Managed Service

ตั้ง backup policy สำหรับฐานข้อมูลหรือ volume ให้ส่งข้อมูลไปยัง storage ที่รองรับ S3 และกำหนด retention ติดตามผลใน backup runs แล้วเลือก run ที่ต้องการเมื่อต้อง restore การสำรองชุดนี้ใช้กับ workload บน Node

## อัปเดต Head และ Agent

แพ็กเกจจากตัวติดตั้ง Head มีบริการ `updater` ใช้ `upberth update status` ดูสถานะ และ `upberth update check` ตรวจ release ใหม่ คำสั่ง `upberth update head` เรียก updater ของ Head ส่วน `upberth update agents` เริ่ม rolling update สำหรับ Agent ที่ออนไลน์

ในเส้นทางปกติ updater ทำ `pg_dump` เพื่อเก็บฐานข้อมูล Head ลง `/backups` ก่อนเปลี่ยน image tag ใน `.env` แล้วสร้าง `server` กับ `web` ใหม่ จากนั้นตรวจ health ของ Control Plane เมื่อสร้างบริการใหม่ไม่สำเร็จหรือ healthcheck ล้มเหลว updater จะพยายามนำค่า image เดิมกลับมา ไฟล์ dump ใช้สำหรับกู้ฐานข้อมูลแยกต่างหากจากการคืน image tag

สำหรับ auto-update ระบบเทียบเวอร์ชันด้วย `SemVer` และตรวจค่า `allow_major_updates` โดยจะกันเฉพาะกรณีที่เลข `major` เพิ่มขึ้น ดูรายละเอียดเกณฑ์การเลือกเลขเวอร์ชันและผลต่อ auto-update ได้ที่ [การกำหนดเวอร์ชันและปล่อย Release](versioning-and-releases.md)

## See Also

- [การกำหนดเวอร์ชันและปล่อย Release](versioning-and-releases.md)
- [ติดตั้งแบบ Self-host และเพิ่ม Node](self-hosting.md)
- [Deploy แอปและ Rollback](application-deployment.md)
- [เริ่มพัฒนาในเครื่อง](local-development.md)
