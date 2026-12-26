# Upberth Redesign Master Plan

ปรับ Upberth ให้เป็นเครื่องมือจัดการ Production ที่อ่านง่าย ทำงานได้เร็ว และแสดงสถานะตรงกับข้อมูลจริง กลุ่มหลักคือ Developer ที่ดูแล VPS เองและทีมขนาดเล็กที่ใช้ Workspace ร่วมกัน ดีไซน์ใช้ shadcn Base Lyra, Neutral, ฟอนต์และโลโก้ปัจจุบันเป็นฐาน

## ผลลัพธ์ที่ต้องเห็น

1. เปิด Overview แล้วแยกได้ว่าอะไรต้องตรวจสอบตอนนี้ ข้อมูลส่วนไหนยังโหลดไม่สำเร็จ และประวัติไหนเป็นเหตุการณ์เก่า
2. กดรายการ Deploy ที่ล้มเหลวแล้วเห็น Build logs ของรายการนั้นทันที รู้แยกกันว่าเวอร์ชันใดกำลังให้บริการและผลของ Deploy ล่าสุดเป็นอย่างไร
3. หา Application และ Service ใน Project ได้ตาม Environment พร้อมเปิดลิงก์เดิม กลับจากหน้า Detail และรีเฟรชโดยรักษาบริบท
4. สร้าง Application จาก GitHub, Git URL, Docker Image หรือ Template ด้วยขั้นตอนเดียวกัน เลือก Create only หรือ Create and deploy ได้อย่างชัดเจน
5. ใช้เดสก์ท็อปจัดการระบบเต็มรูปแบบ และใช้มือถือดูสถานะ อ่าน Logs หรือ Restart และ Rollback ตามสิทธิ์

## เอกสาร

| เอกสาร | ใช้ตัดสินใจเรื่อง |
| --- | --- |
| [01 — Design direction](01-design-direction.md) | ผู้ใช้ งานหลัก และสิ่งที่ควรวัดจากหน้าปัจจุบัน |
| [02 — Information architecture](02-information-architecture.md) | Sidebar, Sitemap, URL และการรักษาบริบท |
| [03 — Design system](03-design-system.md) | วิธีใช้ Preset, tokens และมาตรฐานสถานะ |
| [04 — Screen specifications](04-screen-specifications.md) | โครงแต่ละหน้าจอ ลำดับข้อมูล และเส้นทางการใช้งาน |
| [05 — Component architecture](05-component-architecture.md) | การแบ่ง Feature และ Component ที่นำกลับมาใช้ได้ |
| [06 — Backend requirements](06-backend-requirements.md) | API ที่ใช้ได้ งานที่ต้องเพิ่ม และข้อจำกัดของข้อมูล |
| [07 — Implementation roadmap](07-implementation-roadmap.md) | งาน Phase 0–7, ไฟล์ที่เกี่ยวข้อง และจุด Review |
| [08 — Acceptance criteria](08-acceptance-criteria.md) | เกณฑ์ตรวจรับและแผนทดสอบ Regression |
| [Phase 0 baseline](baseline.md) | ภาพอ้างอิง วิธีรันทดสอบ และสิ่งที่พบจากหน้าจอก่อนปรับ |
| [Delivery and verification](delivery.md) | งานที่ส่งมอบในแต่ละ Phase วิธีตรวจ และขอบเขตข้อมูลที่ใช้ |

## การพัฒนา

เริ่ม Phase 0 ด้วยภาพหน้าจอหลังเข้าสู่ระบบและข้อมูลทดสอบที่ครอบคลุมทั้งระบบปกติและระบบขัดข้อง จากนั้นปรับ Shell และเส้นทาง Overview → Failed deployment → Build logs เป็นชุดแรก แล้วใช้ผล Review ขยายรูปแบบไปยังหน้าที่เหลือ ดู [ลำดับการพัฒนา](07-implementation-roadmap.md) และ [เกณฑ์ตรวจรับ](08-acceptance-criteria.md)

ข้อเท็จจริงในแผนอ้างอิงโค้ดที่ commit `a0eef9a` และเอกสารใน repo ส่วนเส้นทางใหม่ ชื่อ Component และตัวเลขเกณฑ์ใช้งานเป็นข้อกำหนดเสนอสำหรับการพัฒนา ค่า Baseline และผลตรวจหน้าจอจริงเก็บใน Phase 0
