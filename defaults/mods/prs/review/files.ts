import type { FileChange } from "../../../types/pulls.js";

// Show a shared directory just once in a narrow file column. Derive it
// from the whole batch so filtering never changes the displayed paths.
export function commonDirectory(files: Array<FileChange>) {
  if (files.length < 2) {
    return "";
  }
  let directory = files[0].filename;
  while (directory.includes("/")) {
    directory = directory.slice(0, directory.lastIndexOf("/"));
    const prefix = directory + "/";
    if (files.every((file) => file.filename.startsWith(prefix))) {
      return prefix;
    }
  }
  return "";
}

// A browsing cursor is independent of the patch. Moving through batches
// or filtering a renamed path never changes the open diff until selection.
export class FileBrowser {
  n: number;
  files: Array<FileChange>;
  matches: Array<FileChange>;
  at: number;
  query = "";
  pending?: number;
  error?: string;

  constructor(n: number, files: Array<FileChange>, current: FileChange) {
    this.n = n;
    this.files = this.matches = files;
    this.at = Math.max(0, files.indexOf(current));
  }

  filter(query: string) {
    const current = this.matches[this.at];
    this.query = query;
    const tokens = query.toLowerCase().trim().split(/\s+/).filter(Boolean);
    this.matches = !tokens.length
      ? this.files
      : this.files.filter((file) => {
          const paths = [file.filename, file.previous_filename ?? ""].map((path) => path.toLowerCase());
          return tokens.every((token) => paths.some((path) => path.includes(token)));
        });
    this.at = Math.max(0, this.matches.indexOf(current));
  }

  // Fetch only the batch explicitly requested. Failures leave the current
  // choices in place, and the same filter applies to the next batch.
  async turn(by: -1 | 1, total: number, read: (n: number) => Promise<Array<FileChange>>) {
    const n = this.n + by;
    if (this.pending || n < 1 || n > total) {
      return;
    }
    this.pending = n;
    this.error = undefined;
    try {
      const files = await read(n);
      if (!files.length) {
        throw new Error("No more files available.");
      }
      this.n = n;
      this.files = files;
      this.filter(this.query);
    } catch (error) {
      this.error = String(error);
    } finally {
      this.pending = undefined;
    }
  }
}

export const fileBatches = (total: number) => Math.ceil(Math.min(3000, total) / 100);
