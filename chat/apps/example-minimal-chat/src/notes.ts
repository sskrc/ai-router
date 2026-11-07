import { mkdir, readFile, rename, writeFile } from 'node:fs/promises';
import { join } from 'node:path';
import { randomUUID } from 'node:crypto';

export interface Note {
  id: string;
  title: string;
  body: string;
  saved_at: number;
}

/**
 * The app's own data: the notes a user has asked the assistant to keep. A JSON file for each user, written whole
 * and renamed into place. It is what the `save_note` tool changes; a real app has its own database here.
 */
export class Notes {
  private readonly directory: string;

  constructor(directory: string) {
    this.directory = directory;
  }

  private file(owner: string): string {
    // The owner is the app's own user id (here a random one); it is checked before it is a file name.
    if (!/^[A-Za-z0-9-]{1,64}$/.test(owner)) throw new Error('not a user id');
    return join(this.directory, `${owner}.json`);
  }

  async list(owner: string): Promise<Note[]> {
    try {
      return JSON.parse(await readFile(this.file(owner), 'utf8')) as Note[];
    } catch (error) {
      if ((error as NodeJS.ErrnoException).code === 'ENOENT') return [];
      throw error;
    }
  }

  async save(owner: string, note: { title: string; body: string }): Promise<Note> {
    const saved: Note = { id: randomUUID(), title: note.title, body: note.body, saved_at: Math.floor(Date.now() / 1000) };
    await mkdir(this.directory, { recursive: true, mode: 0o700 });
    const file = this.file(owner);
    const temporary = `${file}.${process.pid}.tmp`;
    await writeFile(temporary, JSON.stringify([...(await this.list(owner)), saved]), { mode: 0o600 });
    await rename(temporary, file);
    return saved;
  }
}
