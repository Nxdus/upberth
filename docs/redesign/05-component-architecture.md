# 05 Component architecture

## ขอบเขตโค้ด

```text
apps/web/
  app/                       Next.js routes, layouts, API proxy
  components/
    ui/                      shadcn Base Lyra primitives
    layout/                  Shell, sidebar, breadcrumbs, page header
    shared/                  รูปแบบที่ใช้ร่วมกันจริง
  features/
    overview/                Workspace health and activity
    projects/                Project list, environment and resource views
    applications/            App detail, settings and creation
    deployments/             History, deployment detail and build logs
    nodes/
    services/
    backups/
    monitoring/
    settings/
  hooks/                     Shared hooks with multiple callers
  lib/                       API contracts, data access and route helpers
```

เริ่มจาก Component และ Route ที่มีอยู่ ย้ายหนึ่ง Feature ต่อครั้งและรักษา exports เดิมระหว่างการย้ายตามความจำเป็น โครงข้างต้นเป็นตำแหน่งปลายทางของงานที่ถูกแยก เมื่อสถานะหรือคำสั่งใช้เฉพาะ Feature ให้เก็บไว้ใน Feature นั้น

## การแบ่งความรับผิดชอบ

| จุดเริ่มต้น | สิ่งที่แยกออก | สิ่งที่ตรวจทุกครั้งที่ย้าย |
| --- | --- | --- |
| `app/(dashboard)/layout.tsx`, `dashboard-shell.tsx` | Auth/Workspace context, Shell และ Route adapter ใช้ Breadcrumb และ Sidebar จากคำนิยามปลายทางชุดเดียว | คง Server auth bootstrap, Onboarding gate, links, ปุ่มเดิม และ Proxy API ระหว่างเปลี่ยนหน้าจอ |
| `overview-panel.tsx`, `applications-workspace.tsx` | Workspace health, attention list, Project list และ Project resource tables | แสดงข้อมูลตาม Workspace และรักษาตัวกรองเมื่อเปลี่ยนหน้า |
| `app-detail-panel.tsx` และ `app-*-panel.tsx` | Application header, Overview, Deployments, Runtime logs, Metrics และ Settings sections | คง Live stream, Mutation handlers, Redeploy, Rollback, ค่าฟอร์ม และสิทธิ์เดิม |
| `create-application-dialog.tsx`, `app-templates-dialog.tsx` | Source picker, Source forms, Review และการส่งงานที่คืนค่า Application/Deployment ID | ตรวจ GitHub callback, การสร้างอย่างเดียว และการส่ง Deploy ที่ขัดข้องหลังสร้างสำเร็จ |
| `ops-panels.tsx` | Backups, Observability และ Alerts ตามเจ้าของข้อมูล | คง metric ranges, rules, notification channels และประวัติสำรอง |

เลือก Client Component เมื่อใช้ Browser API, ฟอร์มที่มี State หรือ Live streams ให้ Route และ Layout ทำงานฝั่ง Server ต่อเมื่อเหมาะกับ Authentication และการนำทาง การเก็บข้อมูลข้ามหน้าใช้ขอบเขต Workspace เดียวกับสิทธิ์ของ Session และทดสอบเมื่อ Refresh บางส่วนล้มเหลว

## Component ที่ใช้ซ้ำ

| Component | ประกอบจาก | พฤติกรรม |
| --- | --- | --- |
| `PageHeader` | Heading, Breadcrumb, Button, DropdownMenu | กำหนดชื่อหน้า, บริบท, คำสั่งหลัก และเมนูรอง |
| `ResourceTable` | Table, Empty, Skeleton, Alert | จัด Header, Toolbar และสถานะร่วมกัน ให้ Feature กำหนดคอลัมน์และ action |
| `ResourceStatus`, `DeploymentStatus` | Badge หรือ StatusIndicator เดิม | แปลงสถานะตามประเภท Resource และมีข้อความสำหรับค่าที่ไม่รู้จัก |
| `EnvironmentSelector` | Select | อ่าน Environment ที่อนุญาต รองรับ All และ validation ของ URL |
| `LogViewer` | `container-logs-console.tsx`, ScrollArea, Button, Input | ใช้ UI ร่วมกับ Build และ Runtime แต่ตัวโหลดรับ ID และชนิด Stream ที่ชัดเจน |
| `MetricChart` | Chart, Tooltip และ chart components เดิม | ใช้ token, หน่วย, legend และช่องทางอ่านข้อความแทนกราฟเมื่อเหมาะสม |
| `ConfirmActionDialog` | AlertDialog, Field, Spinner | ระบุเป้าหมายและคำสั่ง กำหนดระดับการยืนยัน และป้องกันการส่งซ้ำ |
| `SettingsSection` | FieldGroup, Field, Separator, Alert | จัดหัวข้อ ปุ่ม Save และผล Validation/Save/Error ต่อ Section |
| `CommandPalette` | Dialog, Input และรายการค้นหาที่รองรับคีย์บอร์ด | ใช้ Resource ของ Workspace ปัจจุบัน มีปุ่มเปิดใน UI และ Ctrl/Cmd+K |
| `CopyButton` | Button, Tooltip และ Toast ตาม Base UI | ยืนยันผลการคัดลอก และบังคับแสดง Secret ตามสิทธิ์ก่อนให้คัดลอก |

ใช้ Component ใน `components/ui` และ variants เดิมเป็นอันดับแรก ถ้าต้องเพิ่ม Primitive ให้ตรวจรายการของโปรเจกต์และ docs จาก shadcn CLI ที่รันด้วย Bun ก่อนใช้ API ของ Base UI เช่น `render` สำหรับแทน Trigger, `DialogTitle` สำหรับ Overlay และ `Field` ที่เชื่อม label/validation เข้ากับ Input กำหนด registry เมื่อมีงานเพิ่ม Component ตามจริง

## ข้อมูล คำสั่ง และ Live streams

- ให้ตัวโหลดข้อมูลคืนสถานะของแต่ละส่วนเป็น Loading, Ready, Empty, Stale หรือ Error เพื่อให้บางส่วนทำงานได้แม้อีกส่วนขัดข้อง รีเซ็ตตัวเลือกและข้อมูลก่อนเริ่มโหลด Workspace อื่น
- ผูกการอ่านเริ่มต้น ประวัติ และ Stream กับ `workspaceId` และ Resource/Deployment ID เดียวกัน ยกเลิก Subscription เมื่อออกจากหน้า สลับ Workspace หรือเลือกเป้าหมายใหม่ ใช้ Stable sequence ของ Build logs เพื่อลดบรรทัดซ้ำเมื่อเชื่อมต่อใหม่
- ให้สถานะ Mutation แยกระหว่าง Submitting, Dispatched และผลสุดท้ายจาก API เก็บค่าฟอร์มและบริบทเมื่อผิดพลาด เมื่อคำตอบเครือข่ายคลุมเครือให้ตรวจงานที่มีอยู่ก่อนเสนอ Retry
- เก็บ shadcn Primitives และ tokens เป็นระบบเดียวกัน ขยายรูปแบบที่ใช้ซ้ำหลังตรวจว่ามีมากกว่าหนึ่ง Feature ต้องการพฤติกรรมเดียวกัน

แหล่งอ้างอิง [Dashboard layout](../../apps/web/app/(dashboard)/layout.tsx), [Shell](../../apps/web/components/dashboard-shell.tsx), [Build stream](../../apps/web/components/app-detail-panel.tsx), [Runtime console](../../apps/web/components/container-logs-console.tsx)
