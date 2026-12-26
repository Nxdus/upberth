# 02 Information architecture

## Sidebar และ Header

| กลุ่ม | ปลายทาง |
| --- | --- |
| ส่วนบน | โลโก้ Upberth, Workspace Switcher, Overview |
| Workspace | Projects, Deployments, Services |
| Infrastructure | Nodes, Backups |
| Monitoring | Observability, Alerts |
| ส่วนล่าง | Settings, User Account และ Theme |

Header แสดง Breadcrumb, ชื่อหน้าปัจจุบัน และปุ่มค้นหาที่มองเห็นได้ ชื่อหน้ากับ Breadcrumb ใช้ชื่อ Resource เดียวกัน Project ใช้ป้าย `Projects` บน Sidebar และ Breadcrumb ส่วน `Applications` เป็นหัวตารางภายใน Project เมนูมือถือใช้ Sidebar เดิมในโหมดเลื่อนออกด้านข้างและปิดเมื่อเลือกปลายทาง

## Sitemap และ URL

| หน้าจอ | URL | สัญญาการนำทาง |
| --- | --- | --- |
| Overview | `/` | ค่าเริ่มต้นของ Workspace |
| Projects, Project, Application | `/applications`, `/applications/{projectId}`, `/applications/{projectId}/{appId}` | ใช้เส้นทางเดิมแม้ป้ายเมนูเปลี่ยน |
| Deployments | `/deployments` | หน้าใหม่สำหรับรายการข้าม Project |
| Deployment detail | `/deployments/{deploymentId}` | เสนอเป็นหน้าเต็มสำหรับลิงก์ตรง ใช้ API detail ใน Phase 3 |
| Application deployment selection | `/applications/{projectId}/{appId}?tab=deployments&deployment={id}` | ลิงก์ Phase 2 เปิด Build logs ของรายการในประวัติแอป เมื่อไม่พบ ID ในข้อมูลที่โหลดให้แสดงข้อความเฉพาะรายการ |
| Nodes, Services, Backups | `/nodes`, `/nodes/{id}/{section}`, `/services`, `/services/{id}/{section}`, `/backups` | คงทั้งหน้า Detail แบบไม่มี section และ section เดิม |
| Observability | `/observability` | ใช้ query สำหรับมุมมองและ Node ที่เลือกเมื่อเพิ่มการแชร์บริบท |
| Alerts | `/alerts`, `/alerts/{alertId}` | เสนอ URL ใหม่ แยกหน้า History จากสถานะ Active เมื่อ API รองรับ เปิดรายละเอียดเต็มได้เมื่ออ่านเหตุการณ์ตาม ID ได้ |
| Settings และ Onboarding | `/settings`, `/settings/{section}`, `/onboarding` | คง routes และเงื่อนไข auth เดิม |
| Create Application | `/applications/new` | เสนอหน้า Wizard และรองรับทางเข้าเดิม `?create_app=1` โดยส่ง Project เดิมไปด้วย |

หน้า Detail ที่เริ่มจาก Side Panel บันทึก ID ใน URL ของหน้ารายการ เช่น `/deployments?deployment={id}` ปุ่ม Esc และ Back ปิด Panel แล้วคืนโฟกัสไปยังแถวเดิม ปุ่ม Open full page ใช้ URL Detail โดยตรง เมื่อเปิดลิงก์ตรงบนจอเล็กให้แสดงรายละเอียดเต็มพื้นที่และเก็บบริบทการย้อนกลับ ตรวจการชนกันของเส้นทางคงที่ `new` กับตัวแปลเส้นทาง ID ของ Shell ก่อนเพิ่ม Route

## Application tabs และลิงก์เดิม

| ปลายทางใหม่ | เส้นทางเดิมที่ต้องรองรับ |
| --- | --- |
| Overview | URL ไม่มี `tab` เปิด Overview ตามพฤติกรรมใหม่ |
| Deployments | `tab=deployments` |
| Logs และ Metrics | `tab=logs`, `tab=metrics` |
| Settings / Source & Build | `tab=docker-preview` เปิด Docker Preview เมื่อ Build strategy รองรับ |
| Settings / Environment Variables | `tab=env` |
| Settings / Domains | `tab=domains` |
| Settings / เครือข่ายและการตั้งค่า Runtime | `tab=runtime` เปิดหน้ารวม Runtime หรือส่วนที่ย้ายมาจาก Runtime |
| Settings / Operations | `tab=ops` |
| Settings / PR Previews | `tab=previews` |
| Terminal | `tab=terminal` เปิด Terminal ตามสิทธิ์ |

Settings ใช้ `tab=settings&section=…` โดยมี mapping กลางสำหรับชื่อส่วนที่อนุญาต ลิงก์เดิมต้องไปถึงงานเดิมแม้ถูกย้ายไปอยู่ใต้ Settings ลิงก์ `?create_project=1` และ query ที่ใช้ใน Onboarding ต้องทำงานต่อหลังปรับ Shell

## การรักษาบริบท

- ใช้ URL เป็นแหล่งอ้างอิงของแท็บ Deployment ID, Environment, คำค้นและตัวกรองที่แชร์ได้ การเปลี่ยนหน้าภายในแอปเดิมต้องอัปเดตหน้าที่แสดงพร้อม URL
- ค่า Environment ที่ระบุในลิงก์มีลำดับก่อนค่าที่จำไว้ จดจำค่าตามผู้ใช้ Workspace และ Project เมื่อ ID ใช้กับ Project ปลายทางไม่ได้ให้เลือก All environments และล้างตัวกรองที่ใช้ไม่ได้
- เมื่อเปิด Resource จากลิงก์ ให้ตรวจ Workspace และความสัมพันธ์กับ Project หรือ Application ก่อนแสดงผล กรณีไม่มีสิทธิ์หรือไม่พบรายการใช้ข้อความทั่วไปที่ไม่เปิดเผยข้อมูลของ Workspace อื่น
- เมื่อสลับ Workspace หรือออกจากระบบ ให้ปิดรายละเอียดและการค้นหาที่เปิดอยู่ ล้างหรือเปลี่ยนขอบเขตข้อมูลและยกเลิกคำขอเดิมก่อนแสดงรายการ ปุ่มค้นหาค้นเฉพาะ Workspace ที่กำลังใช้งาน และคำสั่งเสี่ยงต้องผ่านการยืนยันตามปกติ

แหล่งอ้างอิง [Sidebar เดิม](../../apps/web/components/app-sidebar.tsx), [การแปล Route และการสลับ Workspace](../../apps/web/components/dashboard-shell.tsx), [Route stubs](../../apps/web/app/(dashboard))
