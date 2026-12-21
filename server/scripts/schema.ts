// Prints the SQL for Better Auth's tables: `node scripts/schema.ts`
import { DatabaseSync } from "node:sqlite";
import { getMigrations } from "better-auth/db/migration";
import { authOptions } from "../src/auth.ts";

// The hooks that use the database do not run here
const options = authOptions({ BASE_URL: "https://practice.jannchie.com", BETTER_AUTH_SECRET: "x".repeat(32) }, undefined as never);
const { compileMigrations } = await getMigrations({ ...options, database: new DatabaseSync(":memory:") } as never);
console.log(await compileMigrations());
