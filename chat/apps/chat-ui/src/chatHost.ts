import { createContext, useContext, type ComponentType, type ReactNode } from 'react';
import type { ChatJobKind, ChatJob } from '@sskrc/chat-types/chatJobs';
import type { ApprovalCard } from '@sskrc/chat-types/hostTools';
import type { ChatToolInfo } from '@sskrc/chat-types/chatTools';
import type { OpenPanels } from './openPanels';
import type { AppFile, PendingOperation, ToolTraceItem } from './chatTypes';

/**
 * What the chat asks of the app it sits in (ai-router-2026-11-01.md, F1;
 * chat-product-split-2026-11-07.md, G9).
 *
 * The chat draws a conversation and nothing else. What it needs of the app
 * around it comes through here, so the chat reads none of the app directly
 * and any app can hold it: who is signed in, what the app lets a turn do, how
 * it draws its own cards and names its own tools. Those are plain values every
 * app has (`standaloneChatHost` holds the ones of an app that says nothing).
 *
 * The rest are the app's pieces, and an app gives the ones it has: a viewer of
 * its files, a picture of one, a place where it lists them, a picker of a place,
 * the jobs it follows, a layer its Back button closes. Each is optional, and
 * the chat offers nothing that needs one the app did not give: without a
 * viewer, a file the answer pointed at is its name, kind and size, and a click
 * on it opens nothing; without a picker, a file of the conversation cannot be
 * saved into the app and a question that asks for a place is answered in
 * words. An app with no files at all gives none of them, and the chat is the
 * conversation, the composer, the cards and the voice.
 *
 * A file of the app's is named to the chat by its own tool, by an id of the
 * app's (`AppFile`), and that row is what the chat hands back to these pieces.
 * `packageBoundary.test.ts` keeps the package from reaching past the door (it
 * imports nothing of the app).
 *
 * Components and plain values only, no hooks: a host built from hooks lives
 * in the component that provides it, and this is what it hands over.
 */

/** Who is using the chat: the avatar's look, and the key the choices are kept under (the app's id of the user). */
export interface ChatHostUser {
    id: string;
    isAdmin: boolean;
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

/** The app's viewer of a file of its own, laid over the chat. */
export interface ChatFilePreviewProps {
    /** The file, as the app's tool named it: the viewer finds the app's own record of it by its id (or a field of its own in the row). */
    file: AppFile;
    onClose: () => void;
    onPrev?: () => void;
    onNext?: () => void;
    hasPrev: boolean;
    hasNext: boolean;
}

/** A picture of a file of the app's (a thumbnail), in a square of `size` pixels: the app's own, or an icon of its own when it has none. */
export interface ChatFileThumbnailProps {
    file: AppFile;
    size: number;
}

/**
 * A place in the app chosen by the user: where a file of the conversation is
 * saved, or the answer to a question that asks for one (`ask_user`'s `pick`).
 * `place` is the app's own name of it, which the chat sends back as it is (to
 * the transport's `saveAttachment`, or in the question's answer).
 */
export interface ChatPlacePickerProps {
    isOpen: boolean;
    onClose: () => void;
    /** What may be chosen: a place to put something in (a notebook, a channel), or a file (those only open). */
    pick: 'folder' | 'file';
    icon?: ReactNode;
    title: ReactNode;
    submitLabel: ReactNode;
    onPick: (picked: { place: string }) => void;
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
 * (`delete_note`), or for a card of the app's own tool the `kind` the
 * app gave it (`ApprovalCard::kind`). A kind that is not here is drawn
 * generically from the card's `title`, `summary` and `preview` (`ApprovalCardView`).
 */
export type ChatCardKinds = Readonly<Record<string, ComponentType<ChatCardBodyProps>>>;

/**
 * What an app says of one of its own tools: what it does and the job its card
 * starts (the icon of a call, the bar of a job), and the name it is shown by in
 * each language the app speaks (`labels`). A tool with no label of the language
 * is shown by the name the router sent (its `label`, else the name the model
 * calls it by). `descriptions` is the sentence "what it can do" gives the tool,
 * for the person (not the one the model reads); without one the tool is listed
 * by its name alone. It has no provider: the providers are the chat's built-in
 * tools' (`ToolProvider`), and an app's own tool is none of them (the app gives
 * it or not; it is outside the tool policy's steps).
 */
export type ChatHostTool = Omit<ChatToolInfo, 'provider'> & {
    labels?: Readonly<Partial<Record<'ja' | 'en', string>>>;
    descriptions?: Readonly<Partial<Record<'ja' | 'en', string>>>;
};

/**
 * What an app says of its own tools, by the name the model calls them.
 * AI-Router's own tools are known to the chat (`CHAT_TOOLS`, named by the
 * chat's own words), so an app lists only the tools it offers a turn
 * (`HostToolSpec`), with its own words for them.
 */
export type ChatTools = Readonly<Record<string, ChatHostTool>>;

/**
 * The words an app has for what the chat says in general terms. Each is one
 * sentence in the app's own vocabulary ("Save to the notebook") that replaces the
 * chat's ("Save"); `{{name}}` stands for the file's name. Every one is optional,
 * and one the app leaves out is the chat's own.
 */
export interface ChatHostWords {
    /** The button that saves a file of the conversation into the app (`PlacePicker`). */
    save?: string;
    /** The title of the picker that button opens. */
    saveTitle?: string;
    /** The button on a file's card that shows it where the app lists it (`showInApp`). */
    showInApp?: string;
}

export interface ChatHost {
    user: ChatHostUser | null;
    /** Whether the app lets a turn run with full access (an administrator can take it away). */
    fullAccessEnabled: boolean;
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
    /** The app's own words for the buttons its pieces add, in each language the app speaks. Without them the chat says "Save" and "Open in the app". */
    words?: Readonly<Partial<Record<'ja' | 'en', ChatHostWords>>>;

    // The app's pieces: each is the app's to give, and without one the chat offers nothing that needs it.

    /**
     * The jobs the app follows (its own tools start them). Without it the
     * chat follows none: a call's jobs are not drawn, and a job is handed to
     * nobody.
     */
    jobs?: ChatHostJobs;
    /**
     * The app's viewer of its files. Without it a file the answer pointed at
     * opens nothing: its card is its name, kind and size, and no button.
     */
    FilePreview?: ComponentType<ChatFilePreviewProps>;
    /**
     * A picture of a file of the app's. Without it a file's card has the
     * icon of its kind, and a picture or a video is a row, not a tile.
     */
    FileThumbnail?: ComponentType<ChatFileThumbnailProps>;
    /**
     * Keeps the pictures of the thread's files current while it is mounted:
     * one that is made after its card was drawn replaces the icon. `ids` are
     * the files of the app's the thread shows, those of the kind `'folder'`
     * left out (`presentedThumbnailIds`). Without it a picture is as it was
     * first drawn.
     */
    ThumbnailSync?: ComponentType<{ ids: ReadonlySet<string> }>;
    /** Show a file (of any kind, `'folder'` too) where the app lists them. Without it a file's card has no button for it; the button's words are `words.showInApp`. */
    showInApp?: (file: AppFile) => void;
    /**
     * The app's picker of a place. Without it a file of the conversation
     * cannot be saved into the app from its card (no button), and a question
     * that asks for a place is answered in words.
     */
    PlacePicker?: ComponentType<ChatPlacePickerProps>;
    /**
     * A layer the app's Back button closes, round what the chat lays over
     * itself (a file's viewer, a score). Without it Back is the page's own,
     * and what is laid over the chat closes by its own button.
     */
    BackLayer?: ComponentType<ChatBackLayerProps>;
}

export const ChatHostContext = createContext<ChatHost | undefined>(undefined);

export const useChatHost = (): ChatHost => {
    const host = useContext(ChatHostContext);
    if (host === undefined) {
        throw new Error('useChatHost must be used within a ChatHostContext.Provider');
    }
    return host;
};
