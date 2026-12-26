# การกำหนดเวอร์ชันและปล่อย Release

**Updated:** 2026-12-26\
**Sources:** Semantic Versioning 2.0.0 (Unknown); Upberth Release Workflow (Unknown); Upberth Server updates (Unknown); Cargo workspace (Unknown); Upberth Dashboard package (Unknown); Upberth Git tags and history (Unknown)\
**Raw:** [SemVer 2.0.0](../../raw/upberth/semver-specification.md); [Release workflow](../../raw/upberth/release-workflow.md); [Server updates SemVer](../../raw/upberth/server-updates-semver.md); [Cargo workspace 0.3.0](../../raw/upberth/cargo-workspace-2.md); [Web package](../../raw/upberth/web-package.md); [Release history](../../raw/upberth/release-history.md)

Upberth ใช้รูปแบบเลขเวอร์ชันตามมาตรฐาน **Semantic Versioning 2.0.0 (SemVer)** ในรูป `MAJOR.MINOR.PATCH` (`X.Y.Z`) ทั้งใน pipeline การปล่อย release และในระบบตรวจ/อัปเดตอัตโนมัติของ Control Plane โดยการเลือกเลขเวอร์ชันยังทำแบบกำหนดเอง (manual) ก่อนติด git tag

## ความหมายของเลขทั้ง 3 ตำแหน่ง

| ตำแหน่ง | ชื่อ | เงื่อนไขการเพิ่มเลข | กฎการรีเซ็ต |
| --- | --- | --- | --- |
| `X` (`MAJOR`) | Major | มีการเปลี่ยนแปลงที่ไม่เข้ากับของเดิม (incompatible / breaking change) | รีเซ็ต `MINOR` และ `PATCH` เป็น `0` |
| `Y` (`MINOR`) | Minor | เพิ่มความสามารถใหม่โดยยังเข้ากับของเดิมได้ (backward compatible) หรือทำเครื่องหมาย deprecated | รีเซ็ต `PATCH` เป็น `0` |
| `Z` (`PATCH`) | Patch | แก้บั๊กภายในที่ยังเข้ากับของเดิมได้ | ไม่รีเซ็ตตำแหน่งอื่น |

- เลขแต่ละตำแหน่งเพิ่มแบบตัวเลขต่อเนื่อง ไม่มีเลขศูนย์นำหน้า เช่น `1.9.0 -> 1.10.0 -> 1.11.0` และสามารถต่อท้ายป้าย pre-release หรือ build metadata ได้ (เช่น `0.1.1-rc.1`)
- เวอร์ชันที่ปล่อยแล้วห้ามแก้ไขเนื้อหาซ้ำ ต้องออกเป็นเลขเวอร์ชันใหม่เสมอ
- **ช่วง `0.y.z` (Initial development):** ถือว่ายังอยู่ในระยะพัฒนา โครงสร้างหรือ API ยังเปลี่ยนแปลงได้ตลอดเวลา เมื่อระบบนิ่งและพร้อมกำหนด public API ที่เสถียรจึงขึ้น **`1.0.0`**

## วิธีตัดสินใจเลือกเลขสำหรับ Release ถัดไป

ให้ไล่ตรวจตามลำดับผลกระทบ (ถ้ามีหลายอย่างในรอบเดียวให้ยึดระดับที่สูงกว่า):

1. **Breaking change / ไม่เข้ากับของเดิม** — หากอยู่ตั้งแต่ `1.0.0` ขึ้นไปให้ขยับ `MAJOR` แต่ระหว่างยังอยู่ในช่วง `0.y.z` นิยมขยับ `MINOR` และขึ้น `1.0.0` เมื่อพร้อมรับประกันความเสถียรของ API/การใช้งาน
2. **มีฟีเจอร์ใหม่หรือปรับโครงสร้าง/UI รอบใหญ่** — ขยับ `MINOR` และรีเซ็ต `PATCH` เป็น `0`
3. **แก้บั๊ก ปรับรายละเอียดเล็กน้อย หรือแก้ CI/เอกสารที่ต้องการออก release** — ขยับ `PATCH`

## การใช้งาน SemVer ในระบบของ Upberth

| ส่วนประกอบ | พฤติกรรมที่ผูกกับ SemVer |
| --- | --- |
| `Cargo.toml` | เป็นแหล่งกำหนดเลขเวอร์ชันหลักของ workspace (`version = "0.3.0"`) ซึ่งฝังเข้าคอมโพเนนต์ Rust ผ่าน `CARGO_PKG_VERSION` |
| `apps/web/package.json` | ปัจจุบันยังเป็น `"0.0.1"` และไม่ได้ปรับตาม tag ของ release โดยอัตโนมัติ |
| `.github/workflows/release.yml` | ทำงานเมื่อ push tag `v*` หรือสั่ง `workflow_dispatch` (เลือก `skip_images` / `skip_binaries` ได้) จะ build ไบนารี `upberth-agent` กับ `upberth-cli` พร้อม `SHA256SUMS.txt` สร้าง GitHub Release และสร้าง multi-arch Docker manifest (`amd64`, `arm64`) สำหรับ `server`, `web`, `agent`, `updater` โดยติด tag เป็น `:<VERSION>`, `:<MINOR>` และ `:latest` |
| `crates/upberth-server/src/updates.rs` | ใช้ `SemVer::parse` แยก `major`, `minor`, `patch` และ `prerelease` เทียบความใหม่ด้วย `is_newer_than` และตรวจ `is_major_bump_from` (`self.major > current.major`) เพื่อบังคับเงื่อนไข `allow_major_updates` ใน auto-update ของทั้ง Head และ Agent |

**ข้อควรระวังช่วง `0.y.z`:** เนื่องจาก `is_major_bump_from` ตรวจเฉพาะกรณีที่ `major` เพิ่มขึ้น การอัปเดตระหว่าง `0.y.z` (เช่น `0.1.1` ไป `0.2.0` หรือ `0.2.0` ไป `0.3.0`) จะ **ไม่ถูกนับเป็น major bump** ดังนั้นหากเปิด auto-update ไว้ ระบบจะอัปเดตข้าม `MINOR` ให้เองโดยไม่ต้องเปิด `allow_major_updates` แต่การข้ามไป `1.0.0` จะถูกกันไว้จนกว่าจะเปิดสิทธิ์

## บันทึกประวัติ Release ของ Upberth

| Tag | วันที่ | สรุปการเปลี่ยนแปลงหลัก | หมายเหตุเทียบกับ SemVer |
| --- | --- | --- | --- |
| `v0.1.0` | 2026-12-21 | Release เริ่มต้นของ Upberth | เริ่มต้นช่วง `0.y.z` |
| `v0.1.1` | 2026-12-26 | เพิ่ม 2FA/SSO/SMTP, Tailscale sidecars, S3 backups, mTLS และ agent updater | มีฟีเจอร์ใหม่หลายส่วน แต่ขยับ `PATCH` |
| `v0.1.2` | 2026-12-26 | เพิ่มระบบ update และ auto-update สำหรับ Head, Agent และ CLI พร้อม build Docker multi-arch | มีฟีเจอร์ใหญ่ แต่ขยับ `PATCH` |
| `v0.1.3` | 2026-12-26 | เพิ่ม Cloudflare Origin CA TLS และตัวเลือกติดตั้ง local agent | มีฟีเจอร์ใหม่ แต่ขยับ `PATCH` |
| `v0.1.4` | 2026-12-26 | แก้บั๊ก agent ข้าม re-enrollment เมื่อมี credentials เดิมอยู่แล้ว | ตรงตาม `PATCH` |
| `v0.1.5` | 2026-12-26 | ปรับปรุง runtime, env, template และ UX/UI polish | ขยับ `PATCH` |
| `v0.2.0` | 2026-12-26 | เพิ่ม registries, multi-env, cron jobs, uptime, volume backups, git SSH และ GPU | ตรงตาม `MINOR` |
| `v0.3.0` | 2026-12-26 | Redesign ใหญ่ทั้ง dashboard, workspace isolation, alert lifecycle, onboarding, workspace search และ project canvas | ตรงตาม `MINOR` |

## See Also

- [ดูแลระบบและอัปเดต](operations.md)
- [ภาพรวมและสถาปัตยกรรม](architecture.md)
- [เริ่มพัฒนาในเครื่อง](local-development.md)
