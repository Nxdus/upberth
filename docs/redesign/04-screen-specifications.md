# 04 Screen specifications

## Overview

1. หัวหน้าแสดง Workspace, เวลาที่อัปเดต และ Create ที่รวม New project, New application และ Enroll node ตามสิทธิ์และเงื่อนไขของแต่ละคำสั่ง
2. System health แสดงสถานะจากข้อมูล Node และ Runtime ที่โหลดได้ Needs attention ขึ้นเมื่อมีปัญหาที่ตรวจสอบได้ เช่น Node ที่รายงาน Offline หรือผล Uptime check ล่าสุดที่ล้มเหลว โดยระบุเวลาและปลายทาง Recent alerts แสดงแยกเป็นประวัติ ถ้าข้อมูลสถานะโหลดไม่ครบให้ใช้ Partial data หรือ Unknown
3. สรุปจำนวนทรัพยากรในแถวเดียว จากนั้น Recent deployments, Infrastructure และ Recent activity ใช้ข้อมูลที่ระบบมี แสดง Workspace, Application หรือ Node และเวลาที่เกี่ยวข้อง
4. แถว Failed deployment เปิด Build logs ของ Deployment ID เดิมทันที กรณีไม่มี Node หรือ Project ให้แสดงลำดับเริ่มต้นพร้อมปุ่มเดียวตามขั้นที่ต้องทำต่อ

## Projects และ Project detail

- รายการ Projects มีชื่อ จำนวน Application ตามข้อมูลที่โหลด และทางเข้า Project สำหรับผู้มีสิทธิ์ ใช้ Create project เป็นคำสั่งหลัก
- หน้า Project ใช้ Environment, Search, Filter และ Sort เหนือตาราง `Applications` และ `Services` ตารางแอปให้ความสำคัญกับ Name, Environment, Runtime status, Latest deployment และ Node
- แสดง Service ที่ผูกกับ Project ในกลุ่ม Project services ใช้ข้อความกำกับระดับ Project เพราะ Service record ไม่มี Environment ID เมื่อกรอง Environment ให้แยก Service ที่มีลิงก์กับแอปใน Environment นั้นจาก Service ระดับ Project โดยอาศัยลิงก์ที่ยืนยันได้
- Canvas เป็นมุมมองเสริมใน Phase 7 แสดงเส้นเฉพาะ Service Links ที่ระบบส่งให้ และเปิด Resource ได้จากรายการคู่กัน

## Application detail

Desktop และ Mobile ใช้ชื่อตำแหน่งเดียวกัน มือถือย้ายคำสั่งรองเข้าเมนูและแสดงการนำทางที่เผยรายการที่เข้าถึงได้ครบ

| พื้นที่ | เนื้อหาและพฤติกรรม |
| --- | --- |
| Header | Breadcrumb, Application, Environment, Node, Domain, สถานะ Runtime ตามข้อมูล และปุ่ม Deploy ส่วน Terminal อยู่ในส่วนหัวหรือเมนูคำสั่ง |
| Overview | Active release และ Latest deployment แสดงแยกกัน ตามด้วย Resource usage และ Recent deployments |
| Deployments | สถานะ Commit/Image เวลาส่ง ระยะเวลา ชนิด PR Preview และรายการที่กำลัง Active เลือกแถวแล้วเปิด Build logs ผูกกับ ID เดิม |
| Logs | Runtime logs ระบุ Container หรือ Compose service ที่กำลังดู มีเชื่อมต่อใหม่และ Pause follow Build logs เปิดจาก Deployment |
| Metrics | CPU, Memory และข้อมูลทรัพยากรที่มี พร้อมช่วงเวลา หน่วย และสถานะเมื่อยังไม่มีข้อมูล |
| Settings | General, Source & Build, Environment Variables, Domains, Networking, Storage, Operations, PR Previews และ Danger Zone แสดงส่วนที่ใช้งานได้กับ Application นั้น |

Operations ครอบคลุม Cron, Uptime, Restart หรือ Stop และการย้ายแอปตามความสามารถเดิม Source & Build มี Docker Preview, Git source และ Registry ที่เกี่ยวข้อง Networking และ Storage จัดรายการเดิมที่ตรงกับงาน รวม Tailscale และ Volume backups เมื่อรองรับ Danger Zone รวมการลบที่ต้องยืนยันชื่อ การทำงานกับ Domain, Manual DNS และ Cloudflare คงเส้นทางเดิมในช่วงย้ายหน้าจอ

ตัวอย่างข้อมูลทดสอบสำหรับ Review 2

```text
Project / API                                 Terminal   Deploy
Production       node-01       api.example.test

Overview    Deployments    Logs    Metrics    Settings

Active release                       Latest deployment
abc1234 · Running                    def5678 · Failed
Runtime logs                         View build logs
```

หาก API มี Active release ID แต่ Runtime health ยังไม่ทราบ ให้แสดง Active release พร้อมข้อความ Runtime status unknown สถานะ Deploy แยกจากการเข้าถึง Domain และสถานะ Caddy จึงแสดงคำเตือนการตั้งค่า Proxy เมื่อได้รับจากระบบ

## Create Application และ Deploy

| ขั้น | ผู้ใช้ทำอะไร | เมื่อขัดข้อง |
| --- | --- | --- |
| 1. Select source | เลือก GitHub, Git URL, Docker Image หรือ Template GitHub รองรับเชื่อมต่อและกลับมาที่ขั้นเดิม | แสดงสถานะการเชื่อมต่อ Git และเปลี่ยนวิธีเพิ่มแหล่งที่มาได้ |
| 2. Configure | เลือก Name, Project, Environment, Node และค่าที่จำเป็นตาม Build strategy เปิด Advanced Settings สำหรับพารามิเตอร์ที่เหลือ | บอกช่องที่ผิดในขั้นเดียวกัน เมื่อ Node หรือ Environment ที่เลือกใช้ไม่ได้ให้เสนอรายการที่เลือกได้ |
| 3. Review & deploy | ทวนเป้าหมาย Source/Build, Environment และผลกระทบที่ระบบยืนยันได้ Choose Create only หรือ Create and deploy | หากสร้างแอปสำเร็จแต่ส่ง Deploy ไม่สำเร็จ ให้แสดงลิงก์ของแอปที่สร้างแล้วและ Resume/Retry deploy จาก ID เดิม |

Deploy แอปที่มีอยู่แล้วใช้ diff ที่ API รองรับ เลือก Build logs ของงานใหม่หลังได้รับ ID การส่งงานสำเร็จแสดง Queued/Dispatched จนระบบส่งผลจริง Rollback ระบุ Release เป้าหมายและแสดงเฉพาะเมื่อสิทธิ์ Build strategy และ Image รองรับ Restart หรือ Rollback ใน Production ยืนยันชื่อ Resource และ Environment ถ้า Deploy ยังทำงานอยู่ให้สื่อสารผลหรือข้อจำกัดของการส่งซ้ำตาม API

## หน้าจอที่เหลือ

| หน้า | สิ่งที่นำผู้ใช้และคำสั่งหลัก | เส้นทางและข้อจำกัด |
| --- | --- | --- |
| Deployments | ตารางข้าม Project ตาม Environment, Status และช่วงเวลา Detail แสดง Source, Timeline ที่มีข้อมูล และ Build logs | เริ่มจาก Recent deployments ที่ระบุขอบเขต เพิ่ม Pagination, server filters และลิงก์ Release เต็มใน Phase 3 |
| Nodes | สถานะ Online/Offline, Last seen, Agent version, ทรัพยากรและ Enroll node | Detail มี General, Resources, Proxy, Metrics และ Cleanup คงการควบคุม Proxy, Tailscale และพัดลมเมื่อรองรับ |
| Services | ชนิด, Project, Node, สถานะ และ Add service | Detail มี Config, Logs, Credentials และ Backups คงการควบคุม Container, การเปิดเผย Credentials ตามสิทธิ์ และ Storage จากข้อมูลที่มี |
| Backups | Policies และ History ทำให้เห็นเป้าหมาย แหล่งเก็บ เวลา และผลล่าสุด | Restore ยืนยันชุดสำรองและปลายทาง คัดแยก Volume backups ออกจาก Backup ของ Control Plane ตามข้อมูลจริง |
| Observability | เลือก Node, ช่วงเวลา และ Metric พร้อม Timestamp และหน่วย | แยกการตรวจ Uptime และ SSL ออกจากการดู Metric หาต้นทาง Node ได้จากกราฟหรือผลตรวจ |
| Alerts | รายการ Recent events เปิดรายละเอียดและ Node ต้นเหตุได้ | แยก Rules, Notification channels และ History เพิ่ม Active view เมื่อมี lifecycle |
| Settings | Sidebar ย่อยตาม Team, Security, Git, Registries, Domains, Keys, Audit และ System | คง Section URLs, RBAC, deploy keys, การอัปเดต และสถานะการบันทึกของแต่ละส่วน |
| Authentication และ Onboarding | เข้าสู่ระบบหรือตั้งค่าครั้งแรก → เชื่อม Node → ตรวจการเชื่อมต่อ → สร้าง Project → เริ่มสร้างแอป | คงเงื่อนไขการ Resume, Setup, Enrollment และสิทธิ์เดิม ลิงก์ต่อไปใช้บริบท Workspace ปัจจุบัน |

ดู [Design system](03-design-system.md) สำหรับรูปแบบ Loading, Empty, Error และ Partial data ที่ใช้กับทุกส่วนข้อมูล และ [เกณฑ์ตรวจรับ](08-acceptance-criteria.md) สำหรับการตรวจแต่ละเส้นทาง
