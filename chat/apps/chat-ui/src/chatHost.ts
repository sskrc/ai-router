import { createContext, useContext, type ComponentType, type ReactNode } from 'react';
import type { ChatJobKind, ChatJob } from '@sskrc/chat-types/chatJobs';
import type { ApprovalCard } from '@sskrc/chat-types/hostTools';
import type { ChatToolInfo } from '@sskrc/chat-types/chatTools';
import type { OpenPanels } from './openPanels';
import type { ChatFileRecord } from './chatTransport';
import type { PendingOperation, PresentedFileItem, ToolTraceItem } from './chatTypes';

/**
 * What the chat asks of the app it sits in (ai-router-2026-11-01.md, F1).
 *
 * The chat draws a conversation and nothing else. Whatever needs the app's
 * own pieces (its file viewer, its folder picker, its history, who is signed
 * in, the jobs it follows) comes through here, so the chat reads none of
 * those directly and another app can hold it with a host of its own.
 * `RagSystemChat` is RAG-System's host; `packageBoundary.test.ts` keeps the
 * package from reaching past the door (it imports nothing of the app).
 *
 * Components and plain values only, no hooks: a host built from hooks lives
 * in the component that provides it, and this is what it hands over.
 */

/** Who is using the chat: the avatar's look, and the key the choices are kept under. */
export interface ChatHostUser {
    uid: number;
    is_admin: boolean;
}

/** A job the chat started, as the app learns of it before the server says more. */
export type JobSeed = Partial<ChatJob> & { id: string; kind: ChatJobKind };

/**
 * The jobs the app follows; the chat starts none itself, it hands them over and reads how far they got.
 * A row is the chat's own `ChatJob` (`@sskrc/chat-types/chatJobs`): an app whose jobs have a type of its
 * own hands over rows of that shape, and the chat reads no type of the app's.
 */
export interface ChatHostJobs {
    /** The jobs the app follows now. */
    list: readonly ChatJob[];
    /** Follow a job the chat started. `downloaded`: never fetch its output here (a job of a conversation opened again). */
    track: (seed: JobSeed, options?: { downloaded?: boolean }) => void;
    /**
     * The server's record of a job: `gone` when it has none (it restarted, or
     * the job expired). Rejects when the server cannot be reached; ask again later.
     */
    look: (id: string) => Promise<ChatJob | 'gone'>;
}

/** The file viewer, laid over the chat. */
export interface ChatFilePreviewProps {
    /** The app's record of the file (what its transport's `fileRecord` returned), when the chat could fetch it. */
    file?: ChatFileRecord;
    fileUuid: string;
    filename: string;
    /** Open a video at this moment (milliseconds). */
    videoStartMs?: number;
    onClose: () => void;
    onPrev?: () => void;
    onNext?: () => void;
    hasPrev: boolean;
    hasNext: boolean;
}

/** A folder or a file chosen from the app's own storage; `path` is the answer. */
export interface ChatPathPickerProps {
    isOpen: boolean;
    onClose: () => void;
    /** What may be chosen: a folder, or a file (folders only open). */
    pick: 'folder' | 'file';
    icon?: ReactNode;
    title: ReactNode;
    submitLabel: ReactNode;
    onPick: (picked: { path: string }) => void;
}

/** The cards of the files an answer pointed at (`present_files`). */
export interface ChatPresentedFilesProps {
    items: PresentedFileItem[];
    /** Open `file` in the viewer, paging through `siblings`. */
    onOpenPreview: (file: PresentedFileItem, siblings: PresentedFileItem[]) => void;
    onOpenInExplorer: (file: PresentedFileItem) => void;
}

/** A score the chat kept, drawn and played read-only (the app's own score viewer). */
export interface ChatScoreViewerProps {
    filename: string;
    bytes: Uint8Array;
}

/** Something laid over the chat that the app's Back button closes. */
export interface ChatBackLayerProps {
    /** Back (or anything else that took the layer away) closed it: the chat drops what it shows. */
    onBack: () => void;
    /** `close` is for the user closing it by hand: it takes the layer away the way Back does. */
    children: (close: () => void) => ReactNode;
}

/**
 * What an app's own way of drawing a kind of card is given (F4). It draws the
 * card between the header and the buttons, which are the chat's: a card is
 * answered the same way whoever drew it.
 */
export interface ChatCardBodyProps {
    /** The operation as the server sent it. Its own fields (`preview`, `target`, `card.fields`) are what an app's kind draws from. */
    operation: PendingOperation;
    /** The card in the one shape every app's card has (`cardOf`); an app's kind may leave it unread. */
    card: ApprovalCard;
    /** The call's line, for what it said of the operation (`operation_summary`). */
    trace: ToolTraceItem;
    /** Where a fold of this card is kept in `panels` (add a suffix for each fold the card has). */
    panelKey: string;
    panels: OpenPanels;
}

/**
 * The kinds of card an app draws itself, by kind: an operation's `kind`
 * (`edit_file_replace`), or for a card of the app's own tool the `kind` the
 * app gave it (`ApprovalCard::kind`). A kind that is not here is drawn
 * generically from the card's `title`, `summary` and `preview` (`ApprovalCardView`).
 */
export type ChatCardKinds = Readonly<Record<string, ComponentType<ChatCardBodyProps>>>;

/**
 * What an app says of one of its own tools: what it does and the job its card
 * starts (the icon of a call, the bar of a job), and the name it is shown by in
 * each language the app speaks (`labels`). A tool with no label of the language
 * is shown by the name the router sent (its `label`, else the name the model
 * calls it by). It has no provider: the providers are the chat's built-in
 * tools' (`ToolProvider`), and an app's own tool is none of them (the app gives
 * it or not; it is outside the tool policy's steps).
 */
export type ChatHostTool = Omit<ChatToolInfo, 'provider'> & { labels?: Readonly<Partial<Record<'ja' | 'en', string>>> };

/**
 * What an app says of its own tools, by the name the model calls them.
 * AI-Router's own tools are known to the chat (`CHAT_TOOLS`, named by the
 * chat's own words), so an app lists only the tools it offers a turn
 * (`HostToolSpec`), with its own words for them.
 */
export type ChatTools = Readonly<Record<string, ChatHostTool>>;

export interface ChatHost {
    user: ChatHostUser | null;
    /** Whether the app lets a turn run with full access (an administrator can take it away). */
    fullAccessEnabled: boolean;
    jobs: ChatHostJobs;
    FilePreview: ComponentType<ChatFilePreviewProps>;
    PathPicker: ComponentType<ChatPathPickerProps>;
    /** May load its code when first drawn: the chat holds it in a `Suspense`. */
    ScoreViewer: ComponentType<ChatScoreViewerProps>;
    PresentedFiles: ComponentType<ChatPresentedFilesProps>;
    /**
     * Keeps the thumbnails of the thread's file cards current while it is
     * mounted: one that is made after its card was drawn replaces the icon.
     * `inos` are the files whose thumbnail the server makes.
     */
    PresentedThumbnailSync: ComponentType<{ inos: ReadonlySet<number> }>;
    BackLayer: ComponentType<ChatBackLayerProps>;
    /** Show a file or a folder where the app lists its files. */
    openInExplorer: (file: PresentedFileItem) => void;
    /** How the app draws its own kinds of approval card; every other kind is drawn generically. */
    cardKinds: ChatCardKinds;
    /** The app's own tools, which the chat draws a call of by what each does. */
    tools: ChatTools;
    /**
     * Where the app serves the page a simulation runs in: the address of the
     * package's `simulation-host.html` (`@sskrc/chat-ui/assets/…`), which
     * the app puts out with its two files and the policies they need
     * (README.md of the package). **No default**: an app that does not serve
     * them gives none, and the chat does not offer to run a simulation (it
     * says so, and still shows the source).
     */
    simulationPage?: string;
}

export const ChatHostContext = createContext<ChatHost | undefined>(undefined);

export const useChatHost = (): ChatHost => {
    const host = useContext(ChatHostContext);
    if (host === undefined) {
        throw new Error('useChatHost must be used within a ChatHostContext.Provider');
    }
    return host;
};
