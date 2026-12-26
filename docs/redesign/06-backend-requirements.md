# 06 Backend requirements

Endpoint เดิมในตารางใช้ prefix `/api/v1` ฝั่งเว็บเรียกผ่าน `/api/upberth` และรักษา Workspace scope กับ RBAC ฝั่งเซิร์ฟเวอร์ตามเดิม

| ความสามารถ | สัญญาที่มีในโค้ด | งานเพิ่มและ Phase |
| --- | --- | --- |
| Deployment ข้าม Project | `GET /deployments?limit=` ค่าเริ่มต้น 10 และเพดาน 50 ประวัติต่อแอปมีเพดาน 50 เช่นกัน | Phase 2 แสดง Recent ตามข้อมูลที่มี Phase 3 เพิ่ม Cursor pagination และตัวกรอง Project, Application, Environment, Status และช่วงเวลา |
| Deployment detail และ Logs | `GET /deployments/{id}/logs` และ `/logs/stream` รับ ID ของ Release โดยตรง PostgreSQL มีเพดาน replay 2,000 บรรทัดตามคำสั่งอ่านประวัติเดิม | Phase 2 ใช้ ID ตรงกับแถวที่เลือก Phase 3 เพิ่ม Detail ตาม ID สำหรับลิงก์ตรงที่เก่ากว่าเพดานของรายการ พร้อมแสดงขอบเขต Log ที่โหลดได้ |
| Release ที่ใช้งาน | Application มี `active_deployment_id` และ Deployment มีสถานะของงาน | Phase 2 แยก Active release, Latest deployment และ Runtime health สถานะ Proxy หรือ Uptime ใช้ข้อมูลของระบบนั้น |
| Alert lifecycle | `GET /alerts/events` เป็นประวัติล่าสุดสูงสุด 100 รายการและอาจมีเหตุการณ์ซ้ำเมื่อ Metric เกิน Threshold หลายรอบ | Phase 5 เพิ่ม Active/Resolved และ Detail ตาม ID ให้หน้า Alerts แยก History ออกจากเหตุที่กำลังเกิดขึ้น |
| Deploy review | `GET /applications/{id}/diff` เปรียบเทียบค่าที่บันทึกกับ Active release และแสดงชื่อ Env keys ที่เพิ่ม/ลบ | Phase 3 ใช้ Diff ที่มีและสรุปค่าร่างใน Wizard แยกกัน ค่าที่เปลี่ยนภายใต้ชื่อ Key เดิม, Project-shared env และ Source diff ต้องมีสัญญาเพิ่มก่อนแสดงว่าเปรียบเทียบได้ |
| Project และ Canvas | Application มี Project และ Environment ส่วน Service มี Project แบบ optional และมี explicit `/applications/{id}/service-links` | Phase 2 ใช้ความสัมพันธ์จากข้อมูลที่มี Phase 7 เพิ่มวิธีดึง Graph แบบรวมถ้าการเรียกรายแอปมีต้นทุนสูง |
| Workspace search | หน้าหลักโหลด Project, Application, Node และ Service ใน Workspace อยู่แล้ว | Phase 7 ใช้ข้อมูลปัจจุบันเมื่อครบตามขอบเขตที่ UI ระบุ ขยายไป server-side search เมื่อจำเป็นสำหรับผลลัพธ์นอกชุดข้อมูลที่โหลด |

## สัญญาที่ต้องออกแบบก่อนเพิ่ม API

- **Deployment history และ detail** ใช้ลำดับคงที่ด้วย `created_at` และ `id` ทดสอบลำดับเมื่อเวลาเท่ากันและมี Deploy ใหม่ขณะเปลี่ยนหน้า ใช้ตัวกรองฝั่งเซิร์ฟเวอร์กับรายการเต็ม ให้ Client เดิมที่เรียก `?limit=` ได้รูปแบบเดิม และให้ Detail ตรวจ Workspace พร้อมใช้ Application metadata ที่มีสิทธิ์อ่าน
- **Build logs** ใช้ Deployment ID เป็นขอบเขตทั้ง HTTP และ SSE ระบุเมื่อประวัติไม่ครบตามขีดจำกัดจริง Reconnect ต้องระบุสถานะและจัดการบรรทัดซ้ำ เมื่อใช้ Replay หลังจากบรรทัดสุดท้ายหรือโหลดประวัติเพิ่ม ให้ตรวจว่าฝั่ง API รองรับข้อมูลตาม sequence จริง
- **Alerts** ผูก Incident กับ Workspace, Node และ Rule กำหนดข้อมูลสำหรับ opened/last observed/resolved ให้ชัด นิยาม Recovery จากการวัดใหม่ และแสดง Unknown เมื่อไม่มี Telemetry แยกเหตุซ้ำออกจาก Incident เดียวและเก็บประวัติตามเดิม ตรวจว่า Workspace ของ Node และ Rule ถูกจำกัดก่อนบันทึกหรือแจ้งเตือน
- **Deploy preview** แสดงเฉพาะการเปลี่ยนแปลงที่ยืนยันได้จาก Snapshot และคอนฟิกปัจจุบัน ใช้ค่าที่ปกปิดแล้วและชื่อ Key สำหรับ Environment สำหรับการส่ง Create และ Deploy สองครั้ง ให้ตรวจผลของการสร้างก่อน Retry และนำผู้ใช้กลับไปยัง Application เดิม
- **Canvas** กำหนดขอบเขต Project/Environment และแสดงความสัมพันธ์ข้าม Project เมื่อมีข้อมูลและสิทธิ์ที่ถูกต้อง ใช้เฉพาะ Service Link ที่บันทึกจริง และมีมุมมองตารางเมื่อ Edge หรือ Graph โหลดไม่ครบ
- **Workspace isolation** ตรวจ Session และสิทธิ์ทุกจุดที่ใช้ ID ใหม่ รวม Stream, Detail, filters และค้นหา ทดสอบหลังเปลี่ยน Workspace โดยเฉพาะคำขอที่คืนผลช้า หรือหน้าเดิมกำลังเปิดอยู่

แหล่งอ้างอิง [Routes](../../crates/upberth-server/src/lib.rs), [Deployments และ logs](../../crates/upberth-server/src/routes.rs), [เพดานข้อมูล](../../crates/upberth-server/src/repo.rs), [Deploy diff และ Service Links](../../crates/upberth-server/src/phase2.rs), [Alerts](../../crates/upberth-server/src/phase3.rs), [Alert storage](../../crates/upberth-server/src/ops_store.rs), [Web API types](../../apps/web/lib/api-types.ts)
