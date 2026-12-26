# 08 Acceptance criteria

## ชุดข้อมูลและขนาดหน้าจอ

| ชุดทดสอบ | สิ่งที่ต้องมี |
| --- | --- |
| Workspace ใหม่ | ผู้ใช้ Owner, ไม่มี Node หรือ Project, ทำ Onboarding จนสร้างแอปแรกได้ |
| Workspace ใช้งานปกติ | Project หลาย Environment, แอปหลาย Build strategies, Services มีและไม่มี Project, Deployment และ Runtime logs |
| Workspace มีปัญหา | Release เดิม Active, Release ล่าสุด Failed, Failed release เก่ากว่ารายการล่าสุด, Node Offline, Alert เก่า และ API บางส่วนเรียกไม่ได้ |
| บริบทเปลี่ยน | สอง Workspace ที่ใช้ชื่อ Resource ซ้ำกัน ผู้ใช้หลายบทบาท คำขอ Workspace เดิมคืนผลช้า และการโหลดบางส่วนล้มเหลวหลังสลับทีม |
| การส่งคำสั่งขัดข้อง | สร้างแอปสำเร็จแล้ว Deploy ไม่ผ่าน, Retry, SSE หลุด และ Rollback ที่รองรับหรือไม่รองรับ |

ใช้ Desktop 1440×900, Laptop 1280×800, Mobile 390×844 และทดสอบที่ความกว้าง 320px สำหรับการจัดหน้า เริ่มจากขนาดเหล่านี้เป็นค่าทดสอบเสนอและตรวจทั้ง Light/Dark เสริมด้วยชื่อ Resource ที่ยาว, Logs สายยาว, การซูมหน้า และ Keyboard-only

## เส้นทางตรวจรับ

| ID | ทดสอบ | ผ่านเมื่อ | เริ่มใน |
| --- | --- | --- | --- |
| UX-01 | Overview → Failed deployment | เลือกแถวครั้งเดียวแล้วเห็น Build logs ของ ID ที่เลือก แม้แอปมี Deployment ใหม่กว่า | Phase 2 |
| UX-02 | Active release กับ Latest deployment | เห็น ID และสถานะทั้งสองแยกกัน เมื่อ Runtime ไม่ทราบมีข้อความกำกับ | Phase 2 |
| UX-03 | Deep links และการย้อนกลับ | เปิดลิงก์เดิมและลิงก์ใหม่โดยตรง Refresh หรือ Back/Forward แล้วยังตรงกับ Resource, Tab และตัวกรองที่กำหนด รวมสลับ Tab ภายในแอปเดิม | Phase 1–3 |
| UX-04 | สลับ Project | ตัวกรอง Environment จาก Project ก่อนหน้าที่ไม่ถูกต้องกลับเป็น All รายการถูกต้องและ Resource ของ Project อื่นไม่ปะปน | Phase 2 |
| UX-05 | Create Application | ครบสี่ Source, ค่าที่จำเป็นตรวจในขั้นที่แก้ได้, Create only ใช้งานได้ และ Create and deploy เปิดงานจริงตาม ID | Phase 3 |
| UX-06 | สร้างได้แต่ Deploy ขัดข้อง | UI แสดงแอปที่สร้างแล้วและทำต่อได้โดยไม่สร้างแอปซ้ำ | Phase 3 |
| UX-07 | การจัดการ Production | ผู้ได้รับสิทธิ์ตรวจเป้าหมายก่อน Restart/Rollback และยืนยันชื่อก่อนลบ ผู้มีสิทธิ์อ่านอย่างเดียวสั่งงานไม่ได้ ผลการส่งคำสั่งแยกจากผลรันจริง | Phase 2–6 |
| UX-08 | Logs และ Reconnect | สตรีมของเป้าหมายเดิมถูกปิดเมื่อสลับ ID ข้อมูลของงานเก่าไม่ปนกับงานใหม่ Reconnect ไม่สร้างบรรทัดซ้ำในประวัติที่รองรับ และ UI ระบุเมื่อข้อมูลไม่ครบ | Phase 2–3 |
| UX-09 | Deployment history | ตัวกรองใช้กับประวัติที่ตรงเงื่อนไขทั้งหมดในขอบเขตสิทธิ์ เปลี่ยนหน้าเจอลำดับคงที่ เปิดรายละเอียดของรายการเก่าด้วย URL ได้ | Phase 3 |
| UX-10 | Alert state | Recent events และปัญหาปัจจุบันแยกกัน ผ่านการทดสอบเหตุซ้ำ การฟื้นตัว และ Telemetry ขาดช่วง | Phase 2 และ 5 |
| UX-11 | Workspace และสิทธิ์ | UI, SPA search, URL ตรงและ Stream จำกัดข้อมูลใน Workspace และบทบาทปัจจุบัน รวมกรณี Refresh ผิดพลาดหลังสลับทีม | Phase 1 เป็นต้นไป |
| UX-12 | Mobile operations | ใช้มือถือเปิด Health, Build logs, Runtime logs และคำสั่ง Restart/Rollback ที่รองรับ เห็นเป้าหมายและปุ่มยกเลิกครบ | Phase 2–4 |
| UX-13 | Settings และ Onboarding | ผู้ใช้ใหม่เชื่อม Node และสร้าง Project ได้ ผู้ใช้เดิมเปิดทุก Settings section จาก URL เดิมและ Save ได้ มีคำเตือนเมื่อออกจากฟอร์มที่ยังไม่ได้บันทึก | Phase 6 |
| UX-14 | Keyboard search และ Canvas | เปิด Search ด้วยปุ่มและ Ctrl/Cmd+K, เลือกผลด้วยคีย์บอร์ด, ปิดแล้วคืน Focus และ Canvas แสดงเฉพาะ Edge ที่ระบบยืนยัน พร้อมทางใช้ Table | Phase 7 |
| UX-15 | Infrastructure | เปิด Nodes, Services และ Backups จากลิงก์เดิม ไปถึง Resource ที่เกี่ยวข้อง เปิด Logs/credentials ตามสิทธิ์ และตรวจเป้าหมาย Restore ก่อนส่ง | Phase 4 |

## เกณฑ์ข้ามหน้าจอ

- [ ] ใช้ Base Lyra Neutral, ฟอนต์และ Logo เดิมตาม [Design system](03-design-system.md) คำสั่งหลัก สถานะ และลำดับข้อความอ่านได้ทั้ง Light/Dark
- [ ] หน้าไม่มี Horizontal overflow หรือการตัดปุ่มสำคัญ ตารางและ Logs ที่ต้องเลื่อนมีขอบเขตชัดเจน รายการที่ซ่อนคอลัมน์รองบนมือถือยังเปิดดูข้อมูลได้
- [ ] ทุกพื้นที่ข้อมูลมี Loading, Empty, Full และ Error รวม Partial/Stale และ Permission denied เมื่อเกี่ยวข้อง Retry ใช้ได้ที่ขอบเขตส่วนที่เสีย
- [ ] Keyboard เข้าถึงคำสั่งหลักและ Navigation ครบ มี Focus ที่มองเห็น ชื่อของ Overlay และ Control อ่านได้ และ Focus กลับสู่ตัวเปิดเมื่อปิด ทดสอบ Contrast ระดับ WCAG AA สำหรับข้อความและส่วนควบคุม
- [ ] ปุ่มคำสั่งเสี่ยงระบุ Resource/Environment และแสดงขั้นตอนยืนยันตามความเสี่ยง Secrets ถูกปกปิดเป็นค่าเริ่มต้นและไม่มีค่าจริงใน URL, fixture หรือภาพที่ใช้ Review
- [ ] เปรียบเทียบเวลาและจำนวนคลิกของงานหลักกับชุด Baseline เดิม พร้อมเก็บผลการโหลดหน้าและการเปิด Log ภายใต้เงื่อนไขเดียวกัน

## การทดสอบและหลักฐาน

| ระดับ | ตรวจอะไร |
| --- | --- |
| Web CI | จาก `apps/web` ใช้ `bun run typecheck`, `bun run lint` และ `bun run build` ตาม CI เดิม |
| Rust CI | เมื่อเปลี่ยน Backend ใช้ `cargo test --workspace` และ `cargo clippy --workspace --all-targets -- -D warnings` เพิ่ม Test เฉพาะ API, workspace scope, Alert lifecycle และ Pagination ที่เปลี่ยน |
| Playwright | เพิ่มเคสตาม ID ด้านบน ใช้ Fixture คงที่สำหรับสถานะจำลอง และทดสอบเส้นทาง Auth, workspace switch, deployment/log IDs และ RBAC กับ API ที่รันจริงในชุด Integration |
| Visual และ Accessibility | เก็บ Before/After จาก Route หลังเข้าสู่ระบบ ตรวจ Hallmark `sloplint --scope app --render` บนหน้าที่เปลี่ยน และบันทึกว่าตรวจด้วย Renderer ได้ในหน้าจอใด ตรวจ Focus, Contrast และ Mobile ด้วยตนเอง |
| Review | แนบ URL/ภาพหรือประวัติทดสอบที่สอดคล้องกับ [Review 1–3](07-implementation-roadmap.md) และบันทึกความต่างจาก Baseline |

แหล่งอ้างอิง [CI](../../.github/workflows/ci.yml), [Web scripts](../../apps/web/package.json)
