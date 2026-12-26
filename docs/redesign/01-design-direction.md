# 01 Design direction

## ผู้ใช้และงานหลัก

| ผู้ใช้ | งานประจำ | งานเร่งด่วน |
| --- | --- | --- |
| Developer ที่ดูแล VPS เอง | ผูก Git หรือ Image สร้าง Project และ Deploy | หาเหตุที่ Deploy ไม่ผ่าน ตรวจว่าเวอร์ชันเดิมยังให้บริการได้หรือไม่ |
| ทีม Developer ขนาดเล็ก | แยก Production กับ Staging และส่งลิงก์ให้เพื่อนร่วมทีม | ตรวจ Node, Alert และ Log แล้วเลือกคำสั่งกู้ระบบตามสิทธิ์ |

เดสก์ท็อปเป็นพื้นที่หลักสำหรับจัดการและตั้งค่า มือถือให้ความสำคัญกับการตรวจสถานะ เปิด Build หรือ Runtime logs และใช้ Restart หรือ Rollback ที่ API และสิทธิ์รองรับ

## คุณภาพที่เรียกว่า Professional

- **สถานะตรงกับข้อมูลจริง** แยก Runtime health, Active release, Latest deployment และ Recent alerts พร้อมแหล่งข้อมูลและเวลาที่อัปเดตเมื่อเกี่ยวข้อง
- **อ่านลำดับข้อมูลได้ไว** วางชื่อ Resource, Workspace และ Environment ในตำแหน่งคงที่ ใช้รายการหรือตารางให้ผู้ใช้เทียบข้อมูลหลายแถวได้
- **ทำงานต่อได้ทันที** แถวที่มีปัญหาพาไปยัง Resource หรือ Deployment ที่ตรงกัน คำสั่งหลักอยู่ในตำแหน่งเดิมในหน้าประเภทเดียวกัน
- **ควบคุมผลกระทบได้** แสดงเป้าหมายและขอบเขตก่อนคำสั่ง Production แจ้งสถานะงานระหว่างรอ และให้ขั้นตอนต่อไปเมื่อเกิดข้อผิดพลาด
- **หน้าตาสม่ำเสมอ** ใช้ Base Lyra Neutral เดิม จัดความแตกต่างด้วยขนาดตัวอักษร ตำแหน่ง ระยะห่าง และน้ำหนักของคำสั่ง

องค์ประกอบเด่นบน Application คือ Active release คู่กับ Latest deployment สองค่านี้ตอบคนละคำถาม และต้องพาไปยัง Runtime logs หรือ Build logs ของเป้าหมายที่ระบุได้

## จุดเริ่มต้นจากโค้ด

| สิ่งที่พบ | ผลต่อการใช้งาน | สิ่งที่ต้องตรวจจาก Baseline |
| --- | --- | --- |
| Overview ใช้ประวัติ Alert ตัดสินสถานะ และลิงก์ Deploy พาไปหน้าแอป | อาจเข้าใจว่า Alert เก่ายังเกิดอยู่หรือเปิด logs ผิด Release | เปิดด้วย Alert เก่าและ failed release ที่ตามด้วย release ใหม่ |
| หัวหน้าแอปใช้สถานะ Deploy ล่าสุด และมีแท็บเลื่อนแนวนอนถึงสิบรายการ | สถานะ Deploy กับการให้บริการถูกอ่านรวมกัน และบางคำสั่งค้นพบยาก | ให้ผู้ทดสอบระบุเวอร์ชันที่ใช้งานและหา Runtime/Ops โดยใช้เมาส์และคีย์บอร์ด |
| สร้างแอปทั่วไปและ Deploy เป็นคนละคำสั่ง ส่วน Template ทำต่อได้ทันที | ผู้ใช้ต้องเรียนรู้จุดสิ้นสุดต่างกันตามแหล่งที่มา | วัดจำนวนขั้นตอนถึงสถานะที่ยืนยันได้หลังส่ง Deploy |
| Project บางหน้าซ่อน Environment filter ตามจำนวน Environment | ตัวกรองจาก Project ก่อนหน้าอาจทำให้รายการว่าง | สลับจาก Project หลาย Environment ไปยัง Project ที่มีหนึ่ง Environment |

แหล่งอ้างอิง [Overview](../../apps/web/components/overview-panel.tsx), [Application Detail](../../apps/web/components/app-detail-panel.tsx), [Project](../../apps/web/components/applications-workspace.tsx), [Create Application](../../apps/web/components/create-application-dialog.tsx), [Templates](../../apps/web/components/app-templates-dialog.tsx)

## เป้าหมายสำหรับการทดสอบ

- จากรายการ Failed deployment ที่มองเห็นบน Overview ใช้หนึ่งการเลือกเพื่อเปิด Build logs ของ ID เดิม
- จากหัวหน้า Application ระบุ Workspace, Environment, Active release และผล Deploy ล่าสุดได้โดยไม่เปลี่ยนแท็บ
- ผู้ทดสอบสร้างแอปด้วยค่าพื้นฐานผ่านสามขั้นตอน เลือก Create only ได้ และทำ Deploy ต่อจากแอปที่สร้างแล้วเมื่อการส่ง Deploy ครั้งแรกขัดข้อง
- วัดเวลา จำนวนการโต้ตอบ และข้อผิดพลาดในเส้นทางจริงก่อนและหลัง โดยใช้ข้อมูลและอุปกรณ์ชุดเดียวกัน เก็บค่าจริงใน Phase 0 ก่อนกำหนดเป้าหมายเวลา
