import type { ManagedServiceKind } from "@/lib/api-types"

export const SERVICE_ENGINES: Array<{
  kind: ManagedServiceKind
  label: string
  tagline: string
  defaultPort: string
  exampleName: string
}> = [
  {
    kind: "postgres",
    label: "PostgreSQL 17",
    tagline: "Relational SQL",
    defaultPort: "15432",
    exampleName: "primary-db",
  },
  {
    kind: "redis",
    label: "Redis 7",
    tagline: "In-memory cache",
    defaultPort: "16379",
    exampleName: "app-cache",
  },
  {
    kind: "seaweedfs",
    label: "SeaweedFS S3",
    tagline: "Object storage",
    defaultPort: "18333",
    exampleName: "object-storage",
  },
  {
    kind: "mysql",
    label: "MySQL 8.4",
    tagline: "Relational SQL",
    defaultPort: "13306",
    exampleName: "mysql-db",
  },
  {
    kind: "mariadb",
    label: "MariaDB 11",
    tagline: "MySQL-compatible SQL",
    defaultPort: "13307",
    exampleName: "mariadb-db",
  },
  {
    kind: "mongodb",
    label: "MongoDB 8",
    tagline: "Document NoSQL",
    defaultPort: "27017",
    exampleName: "mongo-db",
  },
  {
    kind: "valkey",
    label: "Valkey 8",
    tagline: "Redis-compatible cache",
    defaultPort: "16380",
    exampleName: "valkey-cache",
  },
  {
    kind: "meilisearch",
    label: "Meilisearch",
    tagline: "Search engine",
    defaultPort: "17700",
    exampleName: "search",
  },
]

export const ENGINE_BY_KIND = Object.fromEntries(
  SERVICE_ENGINES.map((e) => [e.kind, e])
) as Record<ManagedServiceKind, (typeof SERVICE_ENGINES)[number]>

export function formatServiceEngineLabel(
  kind: ManagedServiceKind,
  image?: string | null
): string {
  const baseName =
    ENGINE_BY_KIND[kind]?.label.replace(/\s+\d+(\.\d+)?$/, "") ?? kind
  if (!image) return ENGINE_BY_KIND[kind].label
  const tag = image.split(":")[1]
  const major = tag?.match(/^(\d+)/)?.[1]
  if (major && kind !== "seaweedfs" && kind !== "meilisearch") {
    return `${baseName} ${major}`
  }
  return baseName
}
