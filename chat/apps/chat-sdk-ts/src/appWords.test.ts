import { existsSync, readdirSync, readFileSync, statSync } from 'node:fs';
import { join, relative, sep } from 'node:path';
import { fileURLToPath } from 'node:url';
import { describe, expect, it } from 'vitest';

/**
 * The SDK, and the example app built on it, say nothing of the app the chat was first made for (G12 of
 * chat-product-split-2026-11-07.md, chat-product-split-g12-2026-11-08.md): not its name or its prefixes, not its
 * routes, not its words for a file's id (`uuid`), for the captions of its index or for its photos, nor the name a
 * field took for where it keeps a file (`_storage`). The words are those of the contract's guard (`guards.rs` of
 * host-contract, which reads the types of `@sskrc/chat-types` this package builds on); the screen's is
 * `appWords.test.ts` of chat-ui.
 *
 * What is read is what the package ships (`src`, the README, `package.json`), its fake chat server (`src/testing`),
 * and the example's server and page (`apps/example-minimal-chat`: `src`, `public`), comments and strings too. The
 * tests are not read: they name what they look for.
 *
 * A word that stays is in `ALLOWED`, with why. A finding no entry lets through fails, and so does an entry that
 * lets nothing through.
 */

const appsDir = fileURLToPath(new URL('../..', import.meta.url));

/** What is read, as paths from `chat/apps`. */
const READ = [
  'chat-sdk-ts/src',
  'chat-sdk-ts/README.md',
  'chat-sdk-ts/package.json',
  'example-minimal-chat/src',
  'example-minimal-chat/public',
];

/** The words looked for: what each is, and what is said instead. */
const WORDS = {
  name: { pattern: /rag[-_ ]?system/gi, is: 'the app\'s name', instead: 'say "the app"' },
  prefix: {
    pattern: /\bRAG\b|(?<![A-Za-z])RAG_|(?<![A-Za-z])rag(?=[-_A-Z])|Rag(?=[A-Z])/g,
    is: 'RAG, or a prefix of the app\'s names (its variables, crates, units, sources)',
    instead: 'a name of the chat\'s',
  },
  route: {
    pattern: /\/api\/fs\b|\/api\/v1\/|\/ai\/(?:chat|status|operations)\b/g,
    is: 'a route of the app\'s server',
    instead: 'the method of `ChatTransport` that asks it, or the chat server\'s `/v1/…`',
  },
  id: { pattern: /(?<!random)uuid/gi, is: 'the app\'s id of a file', instead: 'an id (`id`, as `AppFile.id`)' },
  caption: { pattern: /caption/gi, is: 'a row checked for the captions of the app\'s index', instead: 'what a model takes (`images`)' },
  photo: { pattern: /photo/gi, is: 'the app\'s photos (their search, their analysis)', instead: 'nothing: they are the app\'s' },
  place: { pattern: /_storage\b/g, is: 'the name a field took for where the app keeps a file', instead: 'the app (`save_to_app`)' },
} as const;

type Word = keyof typeof WORDS;

interface Allowance {
  word: Word;
  /** What is let through: a word found inside a match of this, on its line. */
  text: RegExp;
  /** The files it is let through in, as paths from `chat/apps`. */
  files: string[];
  /** Why it stays, in a sentence. */
  why: string;
}

/** None: the SDK and its example say none of the words. */
const ALLOWED: Allowance[] = [];

interface Finding {
  file: string;
  line: number;
  word: Word;
  found: string;
  at: number;
}

const filesOf = (path: string): string[] => {
  if (statSync(path).isFile()) return [path];
  return readdirSync(path, { withFileTypes: true }).flatMap((entry) => {
    if (entry.name === 'node_modules' || entry.name === 'dist') return [];
    const child = join(path, entry.name);
    if (entry.isDirectory()) return filesOf(child);
    return /\.(ts|m?js|json|html|css|md)$/.test(entry.name) && !/\.test\.ts$/.test(entry.name) ? [child] : [];
  });
};

const read = (): Array<[string, string]> => READ.flatMap((root) => filesOf(join(appsDir, root)))
  .map((path) => [relative(appsDir, path).split(sep).join('/'), readFileSync(path, 'utf8')]);

/** Every word of `WORDS` in `text`, the file being `file`. */
const findingsIn = (file: string, text: string): Finding[] => text.split('\n').flatMap((line, index) =>
  (Object.keys(WORDS) as Word[]).flatMap((word) => [...line.matchAll(WORDS[word].pattern)].map((match) => ({
    file, line: index + 1, word, found: match[0], at: match.index,
  }))));

/** The entry of `allowed` that lets `finding` (on `line`) through, if one does. */
const allowanceOf = (finding: Finding, line: string, allowed: Allowance[]): Allowance | undefined => allowed.find((entry) => {
  if (entry.word !== finding.word || !entry.files.includes(finding.file)) return false;
  const end = finding.at + finding.found.length;
  return [...line.matchAll(new RegExp(entry.text.source, `${entry.text.flags.replace('g', '')}g`))]
    .some((match) => match.index <= finding.at && end <= match.index + match[0].length);
});

/** What of `text` no entry of `allowed` lets through, as lines to read. */
const unexcusedIn = (file: string, text: string, allowed: Allowance[] = ALLOWED): string[] => {
  const lines = text.split('\n');
  return findingsIn(file, text)
    .filter((finding) => !allowanceOf(finding, lines[finding.line - 1] ?? '', allowed))
    .map((finding) => `${finding.file}:${finding.line}: \`${finding.found}\`, ${WORDS[finding.word].is} (${WORDS[finding.word].instead})`);
};

/** The entries of `allowed` that let nothing through in one of their files. */
const staleIn = (sources: Array<[string, string]>, allowed: Allowance[]): string[] => {
  const used = new Map<Allowance, Set<string>>();
  for (const [file, text] of sources) {
    const lines = text.split('\n');
    for (const finding of findingsIn(file, text)) {
      const entry = allowanceOf(finding, lines[finding.line - 1] ?? '', allowed);
      if (entry) used.set(entry, (used.get(entry) ?? new Set()).add(file));
    }
  }
  return allowed.flatMap((entry) => entry.files.filter((file) => !used.get(entry)?.has(file)).map((file) => `${entry.word} ${entry.text}: nothing to let through in ${file}`));
};

describe('the SDK and its example say nothing of the app the chat was first made for', () => {
  const sources = read();

  it('reads what the package ships, its fake server and the example', () => {
    for (const root of READ) expect(existsSync(join(appsDir, root)), `${root} is not there: what is read has to follow it`).toBe(true);
    const files = sources.map(([file]) => file);
    expect(files.length).toBeGreaterThan(25);
    expect(files).toEqual(expect.arrayContaining([
      'chat-sdk-ts/README.md',
      'chat-sdk-ts/package.json',
      'chat-sdk-ts/src/status.ts',
      'chat-sdk-ts/src/chat.ts',
      'chat-sdk-ts/src/testing/fakeChatServer.ts',
      'example-minimal-chat/src/server.ts',
      'example-minimal-chat/public/chatTransport.js',
    ]));
    expect(files.filter((file) => /\.test\.ts$/.test(file))).toEqual([]);
  });

  it('names none of it, but what the list lets through', () => {
    expect(sources.flatMap(([file, text]) => unexcusedIn(file, text))).toEqual([]);
  });

  it('lets through only what is there, and says why', () => {
    expect(staleIn(sources, ALLOWED)).toEqual([]);
    expect(ALLOWED.filter((entry) => entry.why.trim().split(/\s+/).length < 8 || entry.files.length === 0)).toEqual([]);
  });

  describe('sees a word', () => {
    const breaks = (file: string, text: string) => expect(unexcusedIn(file, text), text).not.toEqual([]);
    const passes = (file: string, text: string) => expect(unexcusedIn(file, text), text).toEqual([]);
    const file = 'chat-sdk-ts/src/thing.ts';

    it('of the app\'s name, its prefixes and its routes', () => {
      for (const text of [
        '// As RAG-System has it.',
        "const page = 'rag-system';",
        "const KEY = 'RAG_DATA_DIR';",
        'import { useRagChatHost } from \'./host\';',
        '/** Searches the RAG index. */',
        "const url = '/api/fs/files/1';",
        '// What `GET /ai/status` answers.',
      ]) breaks(file, text);
    });

    it('of the names the contract had before it was the chat\'s own', () => {
      for (const text of [
        '      caption: false,',
        "    photo: { status: 'off' },",
        'const id = output.uuid;',
        'body.selected_file_uuid = file;',
        'save_to_storage: true,',
        '// The screen reads more than a plain app has (a photo search).',
      ]) breaks(file, text);
      breaks('example-minimal-chat/public/chatTransport.js', "fetchStatus: () => ({ photo: { status: 'off' } }),");
    });

    it('that an entry lets through, only in its files and only inside its text', () => {
      const entry: Allowance = { word: 'id', text: /\bimport \{ v4 as uuid \}/, files: ['chat-sdk-ts/src/ids.ts'], why: 'a made-up entry, to see the list at work' };
      expect(unexcusedIn('chat-sdk-ts/src/ids.ts', "import { v4 as uuid } from 'uuid';", [entry])).toEqual(["chat-sdk-ts/src/ids.ts:1: `uuid`, the app's id of a file (an id (`id`, as `AppFile.id`))"]);
      expect(unexcusedIn('chat-sdk-ts/src/ids.ts', 'import { v4 as uuid } from "x";', [entry])).toEqual([]);
      expect(unexcusedIn('chat-sdk-ts/src/other.ts', 'import { v4 as uuid } from "x";', [entry])).not.toEqual([]);
      expect(staleIn([['chat-sdk-ts/src/ids.ts', 'const a = 1;']], [entry])).toHaveLength(1);
      expect(staleIn([['chat-sdk-ts/src/ids.ts', 'import { v4 as uuid } from "x";']], [entry])).toEqual([]);
    });

    it('and passes what only looks like one', () => {
      for (const text of [
        'onDragStart(event); const DRAG_START = 1; // drag-and-drop, a fragment of a paragraph',
        'const id = crypto.randomUUID();',
        '// The chat server\'s `GET /v1/capabilities`; the app\'s `/api/status`.',
        '// A place in local storage: `localStorage`.',
        'save_to_app: true,',
        'const id = output.id;',
        "body.selected_file_id = file;",
        'images: row.images ?? null,',
      ]) passes(file, text);
    });
  });
});
