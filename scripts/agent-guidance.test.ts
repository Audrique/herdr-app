import { isObject } from "../defaults/shared/json";
import { expect, test } from "bun:test";
import { existsSync, readFileSync } from "node:fs";
import { basename, dirname, resolve, sep } from "node:path";

const root = resolve(import.meta.dir, "..");
const index = resolve(root, ".agents/knowledge/README.md");
const guides = ["AGENTS.md", ...new Bun.Glob(".agents/**/*.md").scanSync({ cwd: root, dot: true })];

function links(file: string) {
  const targets: Array<string> = [];
  Bun.markdown.render(readFileSync(file, "utf8"), {
    link(label, { href }) {
      const [path, anchor] = href.split("#");
      const target = path ? resolve(dirname(file), path) : file;
      expect(target.startsWith(root + sep) && existsSync(target), `${file}: ${href}`).toBe(true);
      if (anchor) {
        // Guidance links use simple, unambiguous heading text.
        const headings = readFileSync(target, "utf8").matchAll(/^#+ (.+)$/gm);
        const ids = Array.from(headings, ([, title]) => title.toLowerCase().replaceAll(" ", "-"));
        expect(ids, `${file}: ${href}`).toContain(anchor);
      }
      targets.push(target);
      return label;
    },
  });
  return targets;
}

test("repository guidance links resolve locally and the knowledge index is reachable", () => {
  for (const guide of guides) {
    const targets = links(resolve(root, guide));
    if (guide === "AGENTS.md") {
      expect(targets).toContain(index);
    }
  }
});

test("repository skills are indexed and have portable discovery metadata", () => {
  const indexed = links(index);
  const skills = guides.filter((file) => basename(file) === "SKILL.md");
  expect(skills.length).toBeGreaterThan(0);
  for (const skill of skills) {
    const file = resolve(root, skill);
    expect(indexed).toContain(file);
    const header = readFileSync(file, "utf8").match(/^---\r?\n([\s\S]+?)\r?\n---\r?\n/);
    if (!header) {
      throw new Error(`Missing frontmatter: ${skill}`);
    }
    const metadata: unknown = Bun.YAML.parse(header[1]);
    if (!isObject(metadata) || typeof metadata.name !== "string" || typeof metadata.description !== "string") {
      throw new Error(`Invalid skill metadata: ${skill}`);
    }
    const { name, description } = metadata;
    expect(name, skill).toMatch(/^[a-z0-9]+(-[a-z0-9]+)*$/);
    expect(name.length).toBeLessThanOrEqual(64);
    expect(file).toBe(resolve(root, ".agents/skills", name, "SKILL.md"));
    expect(description.trim().length, skill).toBeGreaterThan(0);
    expect(description.length).toBeLessThanOrEqual(1024);
  }
});
