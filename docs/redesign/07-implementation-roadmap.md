# 07 Implementation roadmap

## Phase 0 — Baseline

**ผลลัพธ์** มีภาพหน้าจอและขั้นตอนทำซ้ำสำหรับงานหลักก่อนปรับ Shell

- [ ] บันทึกภาพหลังเข้าสู่ระบบของ Overview, Projects, Application, Create, Nodes, Services, Backups, Observability, Alerts และ Settings ใช้ Desktop/Mobile และ Light/Dark ตาม [เกณฑ์ตรวจรับ](08-acceptance-criteria.md)
- [ ] เตรียม Workspace ทดสอบสองชุด มี Production/Staging, ผู้ใช้หลายบทบาท, Node Offline, Alert เก่า, Release Active และ Deploy ล่าสุดที่ Failed พร้อม Logs แยก ID
- [ ] บันทึกจำนวนการเลือก เวลา และผลลัพธ์ของงานหลัก พร้อมเส้นทางเดิมที่ต้องคง เช่น `?tab=env` และ `?create_app=1` ใช้ชุดข้อมูลเดิมตอน Review 2
- [ ] ตั้ง Playwright สำหรับเส้นทางหลักและเก็บรายการความคลาดเคลื่อนที่พบจากหน้าจอจริง

**ไฟล์ตั้งต้น** [ขอบเขตเว็บ](../../apps/web), [Web CI](../../.github/workflows/ci.yml), [Route เดิม](../../apps/web/app/(dashboard))

## Phase 1 — Foundation

**ผลลัพธ์** Sidebar และ Header สื่อ Workspace กับหน้าปัจจุบันตรงกัน และปรับใช้ในหน้าที่มีอยู่ได้

- [ ] ทำ PageHeader, Sidebar grouping, Breadcrumb และ semantics ของ Loading/Empty/Error ด้วย Base Lyra
- [ ] ให้ Route และ Breadcrumb อ่าน mapping ร่วมกัน รักษา URL เก่าและ Auth/Onboarding gate เพิ่มปลายทางควบคู่กับหน้าที่ใช้งานได้จริงใน Phase 2–5
- [ ] จัดขอบเขต Workspace และยกเลิกคำขอเดิมก่อนเปลี่ยนข้อมูลบนหน้าจอ ป้องกันผลลัพธ์เก่าในการโหลดล้มเหลวและสลับหลายครั้ง
- [ ] ทดสอบ Focus, Theme, Keyboard Navigation และ Mobile Sidebar

**ไฟล์ตั้งต้น** [Shell](../../apps/web/components/dashboard-shell.tsx), [Sidebar](../../apps/web/components/app-sidebar.tsx), [Global tokens](../../apps/web/app/globals.css)

**Review 1** เทียบ Sidebar, Header, Type hierarchy, ตาราง, ปุ่มและสถานะในทั้งสองโหมด ด้วยหน้าและข้อมูลที่ใช้จริง

## Phase 2 — Core Experience

**ผลลัพธ์** เปิดรายการ Deploy จาก Overview แล้วถึง Build logs ของรายการเดิมในหนึ่งการเลือก

- [ ] ปรับ Overview ให้ Needs attention ใช้สถานะที่ยืนยันได้ แยกประวัติ Alert และแสดงเมื่อข้อมูลไม่ครบ
- [ ] จัด Project tables, Environment filter และ Project services พร้อมแก้ตัวกรองข้าม Project
- [ ] แยก Application header และ Overview ให้เห็น Active release คู่กับ Latest deployment ย้ายแท็บตาม Sitemap และรักษาลิงก์เดิม
- [ ] เชื่อม Deployment ID ผ่าน URL ไปยัง Release และ Logs ทดสอบเปิดตรง รีเฟรช Back/Forward สลับรายการภายในแอป และกรณีที่ประวัติที่โหลดไม่ครอบคลุม ID

**ไฟล์ตั้งต้น** [Overview](../../apps/web/components/overview-panel.tsx), [Project](../../apps/web/components/applications-workspace.tsx), [Application](../../apps/web/components/app-detail-panel.tsx)

**Review 2** ตรวจสามหน้าหลักด้วยสถานการณ์จริงจากชุดข้อมูล Baseline โดยเฉพาะ Deploy ล่าสุดล้มเหลวแต่ Release เดิมยังให้บริการ

## Phase 3 — Deployment

**ผลลัพธ์** สร้างแอปหรือส่ง Deploy ได้จาก Wizard และดูประวัติข้าม Project ได้พร้อมแชร์ Release

- [ ] ย้าย Source, Configure และ Review เป็น Wizard เต็มหน้า รองรับ GitHub, Git URL, Image และ Template รวม Create only
- [ ] เพิ่ม Deployments list, Detail และ Side Panel กับ API Pagination/filter และ Detail ตาม ID ทดสอบเทียบกับ Client เดิม
- [ ] ใช้ Deploy diff จากค่าที่บันทึกตามขอบเขตที่มี ทดสอบงานต่อเนื่องหลังสร้างสำเร็จแต่ Deploy ล้มเหลว
- [ ] รวมการยืนยัน Rollback และแสดง Release เป้าหมาย ทดสอบการเปิด Build logs ของงาน Rollback หลังได้รับ ID

**ไฟล์ตั้งต้น** [Create Application](../../apps/web/components/create-application-dialog.tsx), [Templates](../../apps/web/components/app-templates-dialog.tsx), [Deployment routes](../../crates/upberth-server/src/routes.rs), [Diff และ Rollback](../../crates/upberth-server/src/phase2.rs)

## Phase 4 — Infrastructure

**ผลลัพธ์** ผู้ใช้จาก Node หรือ Service หา Resource ที่เกี่ยวข้องได้และทำงานสำรองหรือกู้คืนตามสิทธิ์

- [ ] จัด Node list/detail สำหรับ Status, Agent, Resources, Proxy, Metrics และ Cleanup
- [ ] จัด Service list/detail สำหรับ Config, Logs, Credentials, Storage และ Backups
- [ ] จัด Backup policies และ History พร้อมยืนยันเป้าหมาย Restore และแสดงผลตามสถานะของงานจริง
- [ ] ทดสอบ Offline, Resource permissions และคำสั่งบนมือถือ

**ไฟล์ตั้งต้น** [Nodes](../../apps/web/components/node-detail-panel.tsx), [Services](../../apps/web/components/services-panel.tsx), [Service detail](../../apps/web/components/service-detail-panel.tsx), [Backups](../../apps/web/components/ops-panels.tsx)

## Phase 5 — Monitoring

**ผลลัพธ์** ผู้ใช้หา Alert ย้อนหลังและไปถึง Node ที่เกี่ยวข้องได้ เหตุที่กำลังเกิดขึ้นมีสถานะจากเซิร์ฟเวอร์

- [ ] จัด Metrics, Uptime และ Alert history เป็นปลายทางที่แชร์มุมมองได้ แสดง Node/Resource, เวลาวัดและช่วงเวลา
- [ ] เพิ่ม Alert Detail, Rules, Channels และ Active/Resolved ตามสัญญาใน [Backend requirements](06-backend-requirements.md)
- [ ] ทดสอบ Threshold ต่อเนื่อง, Recovery, Node offline และการมองเห็นข้อมูลตาม Workspace

**ไฟล์ตั้งต้น** [Observability](../../apps/web/components/ops-panels.tsx), [Uptime](../../apps/web/components/uptime-checks-panel.tsx), [Alerts API](../../crates/upberth-server/src/phase3.rs)

## Phase 6 — Management

**ผลลัพธ์** ตั้งค่าทีมและระบบได้จากส่วนที่ค้นหาได้ง่าย และเริ่มงานจาก Workspace ใหม่ได้ครบเส้นทาง

- [ ] จัด Settings ตาม Section พร้อม Validation, Save และสถานะ Unsaved changes
- [ ] ตรวจ Login, Initial setup, Onboarding resume, Node enrollment และ Create first project
- [ ] ตรวจ Workspace creation/switching, Team roles, Git/Registry, Domains, Secrets และ Audit

**ไฟล์ตั้งต้น** [Settings](../../apps/web/components/settings-panel.tsx), [Auth](../../apps/web/components/auth-screen.tsx), [Onboarding](../../apps/web/components/onboarding-wizard.tsx)

## Phase 7 — Advanced & Polish

**ผลลัพธ์** ค้นหา Resource ใน Workspace ได้ด้วยเมาส์หรือคีย์บอร์ด และตามความสัมพันธ์จาก Canvas ที่มีหลักฐานได้

- [ ] เพิ่ม Command Palette และ Shortcut พร้อมทดสอบกับ Shortcut ของ Sidebar, Theme และช่องกรอกข้อมูลเดิม
- [ ] เพิ่ม Canvas โดยใช้ Service Links ที่ยืนยันได้และมี Table เป็นมุมมองเริ่มต้น
- [ ] ทบทวน Accessibility, Mobile, Performance, Theme และ Hallmark App Screen ตลอดเส้นทางหลัก เทียบผลกับ Baseline

**ไฟล์ตั้งต้น** [UI primitives](../../apps/web/components/ui), [Projects](../../apps/web/components/applications-workspace.tsx), [Service Links](../../crates/upberth-server/src/phase2.rs)

**Review 3** ตรวจ Release readiness ตาม [เกณฑ์ตรวจรับ](08-acceptance-criteria.md) รวม Live logs, Permission, Error, Mobile และผล Performance

## การส่งมอบแต่ละ Phase

แต่ละชุดงานรวมภาพหน้าจอหรือผลทดสอบที่แสดงสิ่งที่เปลี่ยน ลิงก์เดิมที่ตรวจแล้ว และ API contract ที่เกี่ยวข้อง ใช้ Feature branch และ PR ตามงานย่อย สำหรับ Migration ฝั่ง Backend ให้ตรวจการรองรับข้อมูลและ Client เดิมก่อนเปิด UI ที่พึ่งข้อมูลใหม่ การเปลี่ยน Phase ใช้ผลทดสอบของงานช่วงนั้นและงานที่พึ่งพามัน
