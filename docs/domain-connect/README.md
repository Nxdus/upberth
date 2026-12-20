# Cloudflare Domain Connect

The wildcard template provisions `*.<application-domain>`. The panel template
provisions a dedicated panel hostname if the wildcard does not cover it. Both
templates support IPv4 and IPv6. An instance with two DNS rows opens a separate
Cloudflare approval for each row, since the rows may belong to different zones.

## Provider onboarding

1. Track the two templates in [Domain Connect Templates PR #4157](https://github.com/Domain-Connect/Templates/pull/4157).
2. Generate a dedicated RSA key using `openssl genpkey -algorithm RSA -pkeyopt rsa_keygen_bits:2048 -out domain-connect.pem`.
   Export the public key with `openssl pkey -in domain-connect.pem -pubout -outform DER | openssl base64 -A`.
   Publish it under `_dcpubkeyv1.domainconnect.upberth.nxdus.com` in the
   [Domain Connect TXT format](https://github.com/Domain-Connect/spec/blob/master/Domain%20Connect%20Spec%20Draft.adoc#digitally-sign-requests).
3. Once the templates are merged, follow [Cloudflare's onboarding process](https://developers.cloudflare.com/dns/reference/domain-connect/#setup)
   with both public template URLs and the DNS name of the public key.
4. Deploy the service from `deploy/domain-connect-signer` using Wrangler 4.36
   or later, in the Cloudflare account that manages `nxdus.com`. The Worker
   uses the custom domain `domainconnect.upberth.nxdus.com`. From PowerShell:

   ```powershell
   cd deploy/domain-connect-signer
   Get-Content -Raw 'C:/path/to/domain-connect.pem' | bunx wrangler secret put UPBERTH_DOMAIN_CONNECT_PRIVATE_KEY
   bunx wrangler deploy
   Invoke-RestMethod 'https://domainconnect.upberth.nxdus.com/v1/status'
   ```

   Store the PEM only as a Worker secret or in the operator's secret store.
   Keep `UPBERTH_DOMAIN_CONNECT_KEY_ID` in `wrangler.jsonc` aligned with the
   public TXT record. When rotating, publish the new public key before deploying
   its corresponding secret and key ID, and leave the old public key in place
   while previously issued links are still in use.

## Self-hosted installations

Upberth instances use the central Worker by default. Regular installations
need no private key, Cloudflare API token, or provider registration. The web
server sends the hostname, server address, and record type to the Worker.
Cloudflare presents the DNS change to the logged-in zone owner for approval.

The signer binds the requested record to the public source address seen by
Cloudflare and rate-limits requests per address. Keep the Worker on its custom
domain, with Cloudflare Pseudo IPv4 header rewriting disabled. Use the zone
file when the DNS target runs on a different public IP from the requesting
Upberth web server, such as a separate proxy node or different egress.

Operators running an alternate Upberth signer can set
`UPBERTH_DOMAIN_CONNECT_SIGNER_URL` to its base URL.

In onboarding, **Connect with Cloudflare** uses the values in the domain form.
Review and approve the change in Cloudflare, then select **Continue** to check
public DNS and save. In **Settings → Domains**, save before choosing **Connect
with Cloudflare**. The DNS table and zone-file download are available for manual
setup.
