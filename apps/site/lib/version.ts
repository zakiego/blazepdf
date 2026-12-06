import { readFileSync } from "node:fs"
import { join } from "node:path"

// The released version lives in the Cargo workspace. Read at build time, so the
// site follows each release when main deploys. Server only.
const cargo = readFileSync(join(process.cwd(), "../../Cargo.toml"), "utf8")

export const version = /\[workspace\.package\][^[]*?\bversion\s*=\s*"([^"]+)"/.exec(cargo)?.[1] ?? "0.0.0"
