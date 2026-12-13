/**
 * Facts about the Lega app, read from the Rust crate's Cargo.toml at build
 * time so the page never shows a stale version or repository link.
 */
import { readFileSync } from "node:fs";
import { resolve } from "node:path";

const cargo = readFileSync(resolve(process.cwd(), "../Cargo.toml"), "utf8");

function field(name: string): string {
  const match = cargo.match(new RegExp(`^${name}\\s*=\\s*"([^"]+)"`, "m"));
  if (!match) throw new Error(`Cargo.toml has no "${name}" field`);
  return match[1];
}

export const version = field("version");
export const repository = field("repository");
export const license = field("license");
export const releasesUrl = `${repository}/releases/latest`;
