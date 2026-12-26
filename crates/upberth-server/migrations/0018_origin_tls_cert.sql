-- Optional Cloudflare Origin CA / custom TLS certificate for Full (strict) proxying

ALTER TABLE domain_settings
    ADD COLUMN IF NOT EXISTS origin_cert_pem TEXT,
    ADD COLUMN IF NOT EXISTS origin_key_ciphertext BYTEA,
    ADD COLUMN IF NOT EXISTS origin_key_nonce BYTEA,
    ADD COLUMN IF NOT EXISTS origin_cert_domains TEXT,
    ADD COLUMN IF NOT EXISTS origin_cert_fingerprint TEXT;
