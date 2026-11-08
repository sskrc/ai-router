import { CHAT_TOOLS } from '@sskrc/chat-types/chatTools';
import type { Capabilities, ConnectionState, RowInfo, ServiceState } from '@sskrc/chat-types/capabilities';
import type { ChatTools } from './chatHost';
import { wordsLanguage } from './hostWords';
import { toolLabel } from './traceTimeline';

/**
 * "What it can do", made of what the server says it offers the caller now
 * (`ChatTransport.fetchCapabilities`: the built-in tools of a turn, the
 * models, the services and connections behind them) and what the app says of
 * its own tools (`ChatHost.tools`). The chat knows none of the app's tools and
 * no fixed list of what a server has: a tool the server does not offer, or the
 * policy of the token cuts, is not told of.
 */

export interface GuideSection {
    /** Stable for a React key. */
    id: string;
    title: string;
    body?: string;
    items?: readonly string[];
    /** What is not working now, drawn in the warning tone. */
    notice?: boolean;
}

type Translate = (key: string, vars?: Record<string, unknown>) => string;

export interface GuideInput {
    /** What the server said; null when it could not be read (or the app's server has no such call). */
    capabilities: Capabilities | null;
    /** The app's own tools (`ChatHost.tools`). */
    tools: ChatTools;
    /** The screen's language (`i18n.language`). */
    language: string;
    t: Translate;
}

/**
 * `tool_search` is how the model loads the tools it was not handed at once; the
 * person has nothing to do with it (the server lists it among `names`).
 */
const NOT_TOLD_OF = new Set(['tool_search']);

const builtIn = (name: string): boolean => Object.hasOwn(CHAT_TOOLS, name);

/** Why something is not usable now, by the state the server gave it. `up` and `unavailable` (not set up here) say nothing. */
const isDown = (state: ConnectionState | ServiceState): boolean => state === 'down' || state === 'unknown' || state === 'refused';

/**
 * The rows a turn can name: `rows` lists every connection's models in the
 * order a turn's `model` is looked for in them, so a name that two connections
 * have is called on the first, and the second is not a choice.
 */
const callableRows = (rows: readonly RowInfo[]): RowInfo[] => {
    const seen = new Set<string>();
    return rows.filter((row) => (seen.has(row.name) ? false : (seen.add(row.name), true)));
};

const rowLine = (row: RowInfo, t: Translate): string => {
    const facts = [
        row.images === true ? t('chat.capabilities.models.images') : '',
        row.thinking === 'toggle' || row.thinking === 'always' ? t('chat.capabilities.models.thinking') : '',
        row.tools === false ? t('chat.capabilities.models.noTools') : '',
        row.external ? t('chat.capabilities.models.external') : '',
    ].filter(Boolean);
    const line = facts.length > 0 ? `${row.label} (${facts.join(t('chat.capabilities.models.separator'))})` : row.label;
    return row.state === 'down' ? `${line}: ${t('chat.capabilities.unavailable.states.down')}` : line;
};

/** What is down or not heard of yet: the server behind the chat, a connection, a service a tool calls. */
const noticeItems = (capabilities: Capabilities, t: Translate): string[] => {
    const { router, connections, services } = capabilities;
    const state = (value: ConnectionState | ServiceState) => t(`chat.capabilities.unavailable.states.${value}`);
    return [
        ...(router && isDown(router.state) ? [`${t('chat.capabilities.unavailable.router')}: ${state(router.state)}`] : []),
        // A connection to the router is the `router` line's, when there is one.
        ...connections
            .filter((connection) => isDown(connection.state) && (connection.kind !== 'ai_router' || !router))
            .map((connection) => `${t('chat.capabilities.unavailable.connection', { name: connection.name })}: ${state(connection.state)}`),
        ...services
            .filter((service) => isDown(service.state))
            .map((service) => `${t(`chat.capabilities.services.${service.kind}`)}: ${state(service.state)}`),
    ];
};

/** The sections of the guide, in the order they are drawn. */
export const capabilityGuide = ({ capabilities, tools, language, t }: GuideInput): GuideSection[] => {
    const lang = wordsLanguage(language);
    const own = Object.entries(tools).map(([name, tool]): GuideSection => ({
        id: `app-tool:${name}`,
        title: toolLabel(name, tools, language, t) ?? name,
        body: tool.descriptions?.[lang],
    }));
    const attachments: GuideSection = { id: 'attachments', title: t('chat.capabilities.attachments.title'), body: t('chat.capabilities.attachments.body') };

    if (capabilities === null) {
        return [{ id: 'generic', title: t('chat.capabilities.generic.title'), body: t('chat.capabilities.generic.body') }, ...own, attachments];
    }

    const notices = noticeItems(capabilities, t);
    const rows = callableRows(capabilities.rows);
    const named = capabilities.tools.names.filter((name) => !NOT_TOLD_OF.has(name)).map((name): GuideSection => ({
        id: `tool:${name}`,
        title: toolLabel(name, {}, language, t) ?? name,
        // An MCP server's tool is told of by its name alone: the chat has no sentence for what it does.
        body: builtIn(name) ? t(`chat.capabilities.tools.${name}`) : undefined,
    }));
    return [
        ...(notices.length > 0 ? [{ id: 'unavailable', title: t('chat.capabilities.unavailable.title'), items: notices, notice: true }] : []),
        ...(rows.length > 0 ? [{ id: 'models', title: t('chat.capabilities.models.title'), items: rows.map((row) => rowLine(row, t)) }] : []),
        ...named,
        ...own,
        attachments,
    ];
};
