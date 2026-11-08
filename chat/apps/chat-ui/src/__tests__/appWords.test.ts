import { existsSync, readdirSync, readFileSync, statSync } from 'node:fs';
import { join, relative, sep } from 'node:path';
import { fileURLToPath } from 'node:url';
import { describe, expect, it } from 'vitest';
import { CHAT_TOOLS } from '@sskrc/chat-types/chatTools';

/**
 * The chat says nothing of the app it was first made for (G3 of
 * chat-product-split-2026-11-07.md, chat-product-split-g3-2026-11-08.md): not
 * its name, not its prefixes, not its tools, not its routes, not its words for
 * where it keeps a user's files or how it names one. The chat is for any app;
 * what an app says of its own is the app's (`ChatHost.tools`, `ChatHost.words`),
 * and what the chat asks of a server is a method of `ChatTransport`.
 *
 * What is read is what the package ships (`files` of package.json: `src`,
 * `assets`, the README) and the page of its example, comments and strings too:
 * a comment that names the app is a place that knows it. The tests are not
 * read (`__tests__/`, `*.test.ts(x)`): they name what they look for. The
 * dictionary's sentences are held by `locales.test.ts` too; here its keys are
 * read as well.
 *
 * A word that stays is in [`ALLOWED`] with why: a value of the code (not words
 * the user reads), or a name of the contract on the wire, which is renamed with
 * S3, when RAG-System leaves its copy of v0.2.0 (the record has the names it
 * could take). A finding no entry lets through fails, and so does an entry
 * that lets nothing through.
 */

const packageDir = fileURLToPath(new URL('../..', import.meta.url));

/** What is read, from the package: what it ships, and the page of its example. */
const READ = ['src', 'assets', 'README.md', 'examples/plain-html'];

/** What a read root holds that is not the package's own text: what a build writes, and the tests. */
const SKIPPED = new Set(['node_modules', 'dist', 'out', '__tests__']);

/**
 * The tools of the app's that the chat was made for, as its server had them at
 * the split (its `fileTools.generated.ts`). The app names its tools to the chat
 * (`ChatHost.tools`); the chat does not know one by its name.
 */
const APP_TOOLS = [
    'search_rag', 'search_files', 'list_files', 'list_chat_files', 'read_file', 'open_original_file', 'inspect_file', 'grep_files',
    'edit_file_replace', 'edit_file_lines', 'write_file', 'move_file', 'delete_file', 'create_directory', 'photo_search',
    'save_chat_files', 'present_files',
];

/** The words looked for: what each is, and what the chat says instead. */
const WORDS = {
    name: { pattern: /rag[-_ ]?system/gi, is: 'the app\'s name', instead: 'say "the app"' },
    prefix: {
        pattern: /\bRAG\b|(?<![A-Za-z])RAG_|(?<![A-Za-z])rag(?=[-_A-Z])|Rag(?=[A-Z])/g,
        is: 'RAG, or a name of the app\'s (`RAG_` of its variables, `rag-`/`rag_` of its crates and units, `ragChat…`/`Rag…` of its source)',
        instead: 'a name of the chat\'s',
    },
    tool: { pattern: new RegExp(`\\b(?:${APP_TOOLS.join('|')})\\b`, 'g'), is: 'a tool of the app\'s', instead: 'the app names its tools (`ChatHost.tools`)' },
    route: {
        pattern: /\/api\/fs\b|\/api\/v1\/|\/ai\/(?:chat|status|operations)\b/g,
        is: 'a route of the app\'s server',
        instead: 'a method of `ChatTransport`, which the app implements',
    },
    place: {
        pattern: /folder|フォルダ|explorer|エクスプローラ|ストレージ|_storage\b/gi,
        is: 'the app\'s word for where it keeps files, or its list of them',
        instead: '`AppFile.place`, `ChatHost.showInApp` and `ChatHost.words`',
    },
    id: { pattern: /(?<!random)uuid/gi, is: 'the app\'s id of a file', instead: 'an id (`AppFile.id`)' },
    caption: {
        pattern: /caption rows?\b|for captions\b|\bcaption:\s|row\.caption\b|CaptionModel/g,
        is: 'a model row checked for the captions of the app\'s index',
        instead: 'what a model takes (`images`)',
    },
} as const;

type Word = keyof typeof WORDS;

type Allowance = {
    word: Word;
    /** What is let through: a word found inside a match of this, on its line. Absent: every finding of the word in `files`. */
    text?: RegExp;
    /** The files it is let through in, as paths from the package, each of which has one. Absent: every file read. */
    files?: string[];
    /** Why it stays, in a sentence. */
    why: string;
} & ({ kind: 'code' } | { kind: 'contract'; /** The step that renames it, with the record of the names it could take. */ until: string });

const RENAMED_WITH = 'S3 (chat-product-split-g3-2026-11-08.md)';

const ALLOWED: Allowance[] = [
    {
        word: 'place',
        kind: 'code',
        text: /(['"])folder\1/,
        why: 'a value of the code, not words the user reads: the kind of a file that holds others (`FileKind`) and what a question of `ask_user` asks to be picked (`pick`, of the chat server\'s tool). The words shown are the chat\'s (`chat.question.pickPlace`) or the app\'s (`ChatHost.words`).',
    },
    {
        word: 'place',
        kind: 'code',
        text: /\bFolder(?:Input|Open)?\b|\bfolder(?=: Folder\b)/,
        why: 'names of the code: lucide-react\'s icons (`Folder`, `FolderInput`, `FolderOpen`), and the kind `\'folder\'` as the key of its icon (`KIND_ICONS`).',
    },
    {
        word: 'place',
        kind: 'contract',
        text: /save_to_storage/,
        why: '`save_to_storage` of `JobPayload`, `CodePayload` and `ChatJob` (the generated types of the contract): whether a job\'s output goes into the app or is a download. The chat says it as "saved in the app" (`chat.toolTrace.storage`, whose key follows the field).',
        until: RENAMED_WITH,
    },
    {
        word: 'id',
        kind: 'contract',
        text: /selected[-_]file[-_]uuid|selectedFileUuid/,
        why: '`ChatTurnRequest.selected_file_uuid` and the attribute `selected-file-uuid` of `<ai-chat>` (with the prop that carries it): the app\'s id of the file the user has open, which the turn\'s request carries to the app\'s server.',
        until: RENAMED_WITH,
    },
    {
        word: 'id',
        kind: 'contract',
        text: /source_uuid/,
        why: '`source_uuid` of a job\'s card (`JobPayload`, the generated type; `ToolTraceItem` copies it): the app\'s id of the file a job reads. The chat reads nothing of it.',
        until: RENAMED_WITH,
    },
    {
        word: 'id',
        kind: 'contract',
        text: /ChatJobOutput\.uuid|output\.uuid|\buuid: null\b/,
        files: ['src/chatAttachments.ts', 'src/useChatJobs.ts'],
        why: '`ChatJobOutput.uuid` (the generated type): the app\'s id of what a job made, which the chat reads with `ChatTransport.fileUrl`.',
        until: RENAMED_WITH,
    },
    {
        word: 'id',
        kind: 'contract',
        text: /source\.uuid|^\s*uuid: string;$/,
        files: ['src/chatMessages.ts', 'src/chatTypes.ts'],
        why: '`uuid` of a row of an answer\'s `sources` (`SourceItem`): the rows are the app\'s, carried as they are, and the chat merges them by `source_key`, else by `uuid` and the unit. It draws none of them.',
        until: RENAMED_WITH,
    },
    {
        word: 'caption',
        kind: 'contract',
        files: ['src/chatImagePolicy.ts', 'examples/plain-html/scriptedTransport.js'],
        why: '`ChatModelRow.caption` (the generated type): a row checked for the captions of the app\'s index, which the camera button reads (`cameraOffered`), and which the example\'s status says of its row.',
        until: RENAMED_WITH,
    },
];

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
        if (SKIPPED.has(entry.name)) return [];
        const child = join(path, entry.name);
        if (entry.isDirectory()) return filesOf(child);
        return /\.(tsx?|css|json|html|m?js|md)$/.test(entry.name) && !/\.test\.tsx?$/.test(entry.name) ? [child] : [];
    });
};

const read = (): Array<[string, string]> => READ.flatMap((root) => filesOf(join(packageDir, root)))
    .map((path) => [relative(packageDir, path).split(sep).join('/'), readFileSync(path, 'utf8')]);

/** Every word of `WORDS` in `text`, the file being `file` (a path from the package). */
const findingsIn = (file: string, text: string): Finding[] => text.split('\n').flatMap((line, index) =>
    (Object.keys(WORDS) as Word[]).flatMap((word) => [...line.matchAll(WORDS[word].pattern)].map((match) => ({
        file, line: index + 1, word, found: match[0], at: match.index,
    }))));

/** The entry of `allowed` that lets `finding` (on `line`) through, if one does. */
const allowanceOf = (finding: Finding, line: string, allowed: Allowance[]): Allowance | undefined => allowed.find((entry) => {
    if (entry.word !== finding.word || (entry.files && !entry.files.includes(finding.file))) return false;
    if (!entry.text) return true;
    const end = finding.at + finding.found.length;
    return [...line.matchAll(new RegExp(entry.text.source, `${entry.text.flags.replace('g', '')}g`))]
        .some((match) => match.index <= finding.at && end <= match.index + match[0].length);
});

/** What of `text` no entry of `allowed` lets through, as lines to read. */
const unexcusedIn = (file: string, text: string, allowed: Allowance[] = ALLOWED): string[] => {
    const lines = text.split('\n');
    return findingsIn(file, text)
        .filter((finding) => !allowanceOf(finding, lines[finding.line - 1], allowed))
        .map((finding) => `${finding.file}:${finding.line}: \`${finding.found}\`, ${WORDS[finding.word].is} (${WORDS[finding.word].instead})`);
};

describe('the chat says nothing of the app it was first made for', () => {
    const sources = read();

    it('reads what the package ships and its example', () => {
        for (const root of READ) expect(existsSync(join(packageDir, root)), `${root} is not there: what is read has to follow it`).toBe(true);
        expect(sources.length).toBeGreaterThan(100);
        const files = sources.map(([file]) => file);
        expect(files).toEqual(expect.arrayContaining(['README.md', 'src/chatHost.ts', 'src/locales/ja.json', 'src/AIChat.module.css', 'assets/simulation-host.html', 'examples/plain-html/scriptedTransport.js']));
        expect(files.filter((file) => /(^|\/)__tests__\/|\.test\.tsx?$/.test(file))).toEqual([]);
    });

    it('names none of it, but what the list lets through', () => {
        expect(sources.flatMap(([file, text]) => unexcusedIn(file, text))).toEqual([]);
    });

    it('lets through only what is there: each entry, in each of its files', () => {
        const used = new Map<Allowance, Set<string>>();
        for (const [file, text] of sources) {
            const lines = text.split('\n');
            for (const finding of findingsIn(file, text)) {
                const entry = allowanceOf(finding, lines[finding.line - 1], ALLOWED);
                if (entry) used.set(entry, (used.get(entry) ?? new Set()).add(file));
            }
        }
        const stale = ALLOWED.flatMap((entry) => {
            const where = used.get(entry);
            if (!where) return [`${entry.word} ${entry.text ?? ''}: lets nothing through`];
            return (entry.files ?? []).filter((file) => !where.has(file)).map((file) => `${entry.word} ${entry.text ?? ''}: nothing to let through in ${file}`);
        });
        expect(stale).toEqual([]);
    });

    it('says why each word stays, and when a name of the contract goes', () => {
        const unsaid = ALLOWED.filter((entry) => entry.why.trim().split(/\s+/).length < 8).map((entry) => `${entry.word} ${entry.text ?? entry.files}`);
        expect(unsaid).toEqual([]);
        for (const entry of ALLOWED) {
            if (entry.kind === 'contract') expect(entry.until).toMatch(/^S3 \(chat-product-split-g3-2026-11-08\.md\)$/);
            if (!entry.text) expect(entry.files?.length, `${entry.word}: an entry without a text names its files`).toBeGreaterThan(0);
        }
    });

    it('takes none of the chat\'s own tools for the app\'s', () => {
        expect(APP_TOOLS.filter((tool) => tool in CHAT_TOOLS)).toEqual([]);
    });

    describe('sees a word', () => {
        const breaks = (file: string, text: string) => expect(unexcusedIn(file, text), text).not.toEqual([]);
        const passes = (file: string, text: string) => expect(unexcusedIn(file, text), text).toEqual([]);

        it('of the app\'s name and its prefixes, in code, a string or a comment', () => {
            for (const text of [
                '// The app\'s chat (RagSystemChat) draws it.',
                '/** As RAG-System says it. */',
                "const page = 'rag-system';",
                "const KEY = 'RAG_DATA_DIR';",
                'window.dispatchEvent(new Event(\'rag-mini-audio-started\'));',
                'import { useRagChatHost } from \'./host\';',
                '// See ragChatTransport.ts.',
                '"label": "RAG検索"',
            ]) breaks('src/Thing.tsx', text);
        });

        it('of the app\'s tools and routes', () => {
            for (const text of [
                "if (call.tool === 'search_rag') return;",
                "t('chat.tools.write_file')",
                'const url = `/api/fs/files/${id}`;',
                "const ready = '/api/v1/worker/llm/ready';",
                '/** What `GET /ai/status` answers. */',
                '// Sent to `POST /ai/chat`.',
            ]) breaks('src/Thing.tsx', text);
        });

        it('of the app\'s places and ids, said as words or names', () => {
            for (const text of [
                '// Save it to the user\'s folder.',
                '"save": "フォルダに保存"',
                '"open": "Open in Explorer"',
                '"saved": "ストレージに保存"',
                'const user_storage = 1;',
                'const id = file.uuid;',
                'const fileUuid = row.id;',
            ]) breaks('src/Thing.tsx', text);
        });

        it('that is let through, where it is not let through', () => {
            breaks('src/Thing.ts', "const out = { name, uuid: null, ready: false };");
            breaks('src/Thing.ts', 'const id = output.uuid;');
            breaks('src/Thing.ts', 'const key = source.uuid;');
            breaks('src/Thing.ts', 'export const offered = (rows: Array<{ caption: boolean }>) => rows.some((row) => row.caption);');
            passes('src/useChatJobs.ts', "const out = { name, uuid: null, ready: false };");
            passes('src/chatImagePolicy.ts', 'rows.some((row) => row.caption);');
            // An entry's text has to hold the word, not only stand on its line.
            breaks('src/Thing.ts', "const kind = 'folder'; // the user's folder");
        });

        it('and passes what only looks like one', () => {
            for (const text of [
                'onDragStart(event); const DRAG_START = 1; // drag-and-drop, a fragment of a paragraph',
                '// Private windows and blocked storage: the choice does not persist. localStorage, sessionStorage.',
                "const id = randomUUID();",
                'const files = event.presented_files;',
                '/** The server\'s `GET /v1/capabilities`. */',
                "attachmentUrl: (id) => `/api/app/chat/attachments/${id}`,",
                "if (file.kind === 'folder') return;",
                'import { FolderOpen } from \'lucide-react\';',
                "selected_file_uuid: fields.selectedFileUuid,",
                'save_to_storage: event.save_to_storage,',
                '<p className={styles.caption}>{caption.text}</p> // its last line is the caption',
                '// ai-chat-session-storage-2026-09-23.md',
            ]) passes('src/Thing.tsx', text);
        });
    });
});
