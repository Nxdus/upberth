import { Buffer } from "node:buffer";
import { createPrivateKey, sign } from "node:crypto";
import { isIP } from "node:net";

const CLOUDFLARE_API = "https://api.cloudflare.com/client/v4/dns/domainconnect";
const CLOUDFLARE_APPLY = "https://dash.cloudflare.com/domainconnect";
const TEMPLATE_PATH =
  "/v2/domainTemplates/providers/upberth.nxdus.com/services";
const HOSTNAME =
  /^(?=.{1,253}$)(?:[a-z0-9](?:[a-z0-9-]{0,61}[a-z0-9])?\.)+[a-z0-9](?:[a-z0-9-]{0,61}[a-z0-9])?$/;

function json(body, status = 200, headers = {}) {
  return Response.json(body, {
    status,
    headers: { "Cache-Control": "no-store", ...headers },
  });
}

function error(message, status, headers) {
  return json({ error: message }, status, headers);
}

function signingConfig(env) {
  const pem = env.UPBERTH_DOMAIN_CONNECT_PRIVATE_KEY;
  const keyId = env.UPBERTH_DOMAIN_CONNECT_KEY_ID;
  if (!pem || !keyId || !/^[a-z0-9_-]{1,63}$/.test(keyId)) return null;

  try {
    const key = createPrivateKey(pem.replaceAll("\\n", "\n"));
    if (key.asymmetricKeyType !== "rsa") return null;
    if ((key.asymmetricKeyDetails?.modulusLength ?? 0) < 2048) return null;
    return { key, keyId };
  } catch {
    return null;
  }
}

function normalizeIp(ip) {
  if (typeof ip !== "string" || ip.includes("%")) return null;
  const family = isIP(ip);
  if (family === 4) return ip;
  if (family === 6) return new URL(`http://[${ip}]/`).hostname.slice(1, -1);
  return null;
}

async function readRequest(request) {
  if (
    request.headers.get("Content-Type")?.split(";")[0] !== "application/json"
  ) {
    return null;
  }
  const reader = request.body?.getReader();
  if (!reader) return null;
  const buffer = new Uint8Array(1024);
  let size = 0;
  try {
    for (;;) {
      const { value, done } = await reader.read();
      if (done)
        return JSON.parse(new TextDecoder().decode(buffer.subarray(0, size)));
      if (size + value.length > buffer.length) {
        void reader.cancel().catch(() => {});
        return null;
      }
      buffer.set(value, size);
      size += value.length;
    }
  } catch {
    return null;
  } finally {
    reader.releaseLock();
  }
}

async function findZone(hostname) {
  const endpoint = new URL("https://cloudflare-dns.com/dns-query");
  endpoint.search = new URLSearchParams({ name: hostname, type: "SOA" });
  const response = await fetch(endpoint, {
    headers: { Accept: "application/dns-json" },
    redirect: "error",
    signal: AbortSignal.timeout(3000),
  });
  if (!response.ok) throw new Error("DNS lookup failed");
  const data = await response.json();
  if (data.Status !== 0 && data.Status !== 3)
    throw new Error("DNS lookup failed");
  // NODATA and NXDOMAIN include the enclosing zone's SOA in the authority section.
  const candidates = [...(data.Answer ?? []), ...(data.Authority ?? [])]
    .filter((record) => record.type === 6)
    .map((record) => record.name.toLowerCase().replace(/\.$/, ""))
    .filter(
      (name) =>
        HOSTNAME.test(name) &&
        (name === hostname || hostname.endsWith(`.${name}`)),
    )
    .sort((a, b) => b.length - a.length);
  const domain = candidates[0];
  if (!domain) return null;
  return {
    domain,
    host: hostname.slice(0, Math.max(0, hostname.length - domain.length - 1)),
  };
}

async function cloudflareGet(path) {
  return fetch(`${CLOUDFLARE_API}${path}`, {
    redirect: "error",
    signal: AbortSignal.timeout(4000),
  });
}

async function signRequest(request, env) {
  // Deployed only as a Worker custom domain. Cloudflare supplies the peer IP.
  const peer = normalizeIp(request.headers.get("CF-Connecting-IP"));
  if (
    !peer ||
    peer === "2a06:98c0:3600::103" ||
    request.cf?.worker?.upstream_zone
  ) {
    return error("Could not identify the requesting Upberth server.", 403);
  }
  if (!(await env.SIGN_REQUESTS.limit({ key: peer })).success) {
    return error("Too many connection attempts. Try again in a minute.", 429, {
      "Retry-After": "60",
    });
  }

  const body = await readRequest(request);
  const { service, hostname, ip } = body ?? {};
  if (
    (service !== "wildcard" && service !== "panel") ||
    typeof hostname !== "string" ||
    !HOSTNAME.test(hostname) ||
    !normalizeIp(ip)
  ) {
    return error("Provide a valid domain, DNS record, and server IP.", 400);
  }
  if (normalizeIp(ip) !== peer) {
    return error(
      "The server IP differs from this Upberth installation's public outgoing IP. Use the zone file to configure this address.",
      422,
    );
  }

  const config = signingConfig(env);
  if (!config)
    return error("The Upberth signing service is not configured.", 503);
  const zone = await findZone(hostname);
  if (!zone) return error("Could not find the domain's public DNS zone.", 422);

  const template = `${TEMPLATE_PATH}/${service}`;
  const [discovery, availability] = await Promise.all([
    cloudflareGet(`/v2/${zone.domain}/settings`),
    cloudflareGet(template),
  ]);
  if (discovery.status === 404) {
    return error("This DNS zone is not connected to Cloudflare.", 422);
  }
  if (!discovery.ok)
    return error("Cloudflare DNS discovery is unavailable.", 502);
  const provider = await discovery.json();
  if (
    provider.providerId !== "cloudflare.com" ||
    provider.urlSyncUX !== CLOUDFLARE_APPLY
  ) {
    return error(
      "Cloudflare did not advertise DNS approval for this zone.",
      422,
    );
  }
  if (availability.status === 404) {
    return error(
      "The Upberth template is awaiting Cloudflare onboarding.",
      503,
    );
  }
  if (!availability.ok)
    return error("Could not verify the Cloudflare template.", 502);

  const query = new URLSearchParams({
    domain: zone.domain,
    groupId: isIP(ip) === 4 ? "ipv4" : "ipv6",
    ip,
  });
  if (zone.host) query.set("host", zone.host);
  const canonical = query.toString();
  const signature = sign("sha256", Buffer.from(canonical), config.key).toString(
    "base64",
  );
  query.set("key", config.keyId);
  query.set("sig", signature);
  return json({ url: `${CLOUDFLARE_APPLY}${template}/apply?${query}` });
}

export default {
  async fetch(request, env) {
    const path = new URL(request.url).pathname;
    if (path === "/v1/status") {
      if (request.method !== "GET")
        return error("Method not allowed.", 405, { Allow: "GET" });
      return json({ enabled: Boolean(signingConfig(env)) });
    }
    if (path !== "/v1/sign") return error("Not found.", 404);
    if (request.method !== "POST")
      return error("Method not allowed.", 405, { Allow: "POST" });

    try {
      return await signRequest(request, env);
    } catch {
      return error(
        "Could not prepare Cloudflare approval. Try again or download the zone file.",
        502,
      );
    }
  },
};
