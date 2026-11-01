import { createInstance, type i18n as I18n } from 'i18next';
import { I18nextProvider } from 'react-i18next';
import { createRoot, type Root } from 'react-dom/client';
import { ShortcutProvider } from '@rag-system/ui-kit/shortcuts';
import { ThemeContext, type ThemeContextValue } from '@rag-system/ui-kit/theme/ThemeContext';
import { DEFAULT_THEME, isResolvedTheme, type ResolvedTheme } from '@rag-system/ui-kit/theme/theme';
import AIChat from './AIChat';
import { ChatHostContext, type ChatHost } from './chatHost';
import { ChatTransportContext, type ChatTransport } from './chatTransport';
import { ELEMENT_LANGUAGES, elementResources, type ElementLanguage } from './elementLocales';
import { standaloneChatHost } from './standaloneChatHost';
export { noSpeech, unsupportedTransport } from './unsupportedTransport';
import './aiChatElement.css';

/**
 * The chat as a custom element, `<ai-chat>`, for a page that is not React
 * (ai-router-2026-11-01.md §7, F6d): one import registers it and one tag
 * places it. It is the same `AIChat` the apps hold as a component, in a React
 * root of its own that the element owns.
 *
 * **Light DOM**: the chat draws into the element itself, not into a shadow
 * root. The names of its CSS Modules are hashed, so they do not collide with
 * the page's, its dialogs are drawn on `<body>` where a shadow root would not
 * reach them, and the page paints it with CSS variables (`--chat-*`, set on
 * the element or above it). The price is the one every light-DOM piece has:
 * the page's own rules reach in (and the kit's sheet, which the element
 * brings, resets `margin`/`padding` and sets the page's font and ground).
 *
 * What the page gives it:
 *
 *  - attributes (strings): `theme` (`dark` or `light`; without it the page's
 *    `data-theme`, else dark), `locale` (`ja` or `en`; without it the page's
 *    `lang`, else `en`), `embedded` (the narrow panel of an editor), `autofocus`,
 *    `selected-file-uuid` (the file the user has open, for an app that has one);
 *  - properties (objects): `transport` (a `ChatTransport`: how the chat
 *    reaches its server; nothing is drawn until it is set), `host` (what the
 *    app adds of a `ChatHost`; the rest is `standaloneChatHost`), `colors`
 *    (`--chat-*` variables, as an alternative to a stylesheet).
 *
 * The element draws again when any of them changes, and takes everything it
 * made with it when it leaves the page: the React root, the dialogs it put on
 * `<body>`, the keyboard listener, the observers. Moving it in the document
 * (an `appendChild` of an element already in the page) keeps it.
 *
 * The words are the element's own: an i18next instance of its own, started
 * with the kit's and the chat's bundles (`elementLocales.ts`), so a page with
 * no i18next has them and a page with its own does not change; the page's
 * words are not in it (a card of the app's own kind that says something is
 * written with the app's words in the card).
 *
 * Nothing here adds an inline script or an inline style: the colours are set
 * through the CSSOM (`style.setProperty`), which a `style-src` without
 * `'unsafe-inline'` allows, and the stylesheet is a file (`dist/chat-ui.css`
 * for a page with no bundler; a bundler writes it for the page that has one).
 */

export const AI_CHAT_ELEMENT = 'ai-chat';

/** The variables `colors` may set: the chat's own (`chatTheme.skin.css`). */
const COLOR_NAME = /^--chat-[a-z0-9-]+$/;

const languageOf = (value: string | null | undefined): ElementLanguage | null => {
    const primary = (value ?? '').trim().toLowerCase().split('-')[0];
    return (ELEMENT_LANGUAGES as readonly string[]).includes(primary) ? (primary as ElementLanguage) : null;
};

const themeOf = (value: string | null | undefined): ResolvedTheme | null => {
    const theme = (value ?? '').trim().toLowerCase();
    return isResolvedTheme(theme) ? theme : null;
};

/** Properties set on an element before its class was defined sit on the instance and hide the accessors; set them again through the class. */
const UPGRADED_PROPERTIES = ['host', 'transport', 'colors'] as const;

export class AiChatElement extends HTMLElement {
    static readonly observedAttributes = ['theme', 'locale', 'embedded', 'autofocus', 'selected-file-uuid'];

    #root: Root | null = null;
    #i18n: I18n | null = null;
    #transport: ChatTransport | undefined;
    #hostInit: Partial<ChatHost> | undefined;
    /** `standaloneChatHost` under what the app gave: one object until `host` is set again, so the chat's hooks see no change. */
    #host: ChatHost = standaloneChatHost;
    #colors: Record<string, string> = {};
    #colorNames = new Set<string>();
    #themeContext: ThemeContextValue | null = null;
    #stampedTheme = false;
    #pageThemeWatch: MutationObserver | null = null;
    #scheduled = false;

    /** How the chat reaches its server. Nothing is drawn until it is set. */
    get transport(): ChatTransport | undefined {
        return this.#transport;
    }
    set transport(transport: ChatTransport | undefined) {
        this.#transport = transport;
        this.#schedule();
    }

    /** What the app adds of a `ChatHost` (the pieces it has; the rest is `standaloneChatHost`). */
    get host(): Partial<ChatHost> | undefined {
        return this.#hostInit;
    }
    set host(host: Partial<ChatHost> | undefined) {
        this.#hostInit = host;
        const given = Object.fromEntries(Object.entries(host ?? {}).filter(([, value]) => value !== undefined));
        this.#host = { ...standaloneChatHost, ...given };
        this.#schedule();
    }

    /** `--chat-*` variables for this chat, as an alternative to a stylesheet; a name that is not one is refused. */
    get colors(): Record<string, string> {
        return this.#colors;
    }
    set colors(colors: Record<string, string> | undefined) {
        const next: Record<string, string> = {};
        for (const [name, value] of Object.entries(colors ?? {})) {
            if (COLOR_NAME.test(name) && typeof value === 'string') next[name] = value;
            else console.warn(`<${this.localName}>: "${name}" is not a chat variable (--chat-*) and is not set`);
        }
        this.#colors = next;
        this.#applyColors();
    }

    connectedCallback() {
        for (const name of UPGRADED_PROPERTIES) {
            if (Object.prototype.hasOwnProperty.call(this, name)) {
                const value = (this as unknown as Record<string, unknown>)[name];
                delete (this as unknown as Record<string, unknown>)[name];
                (this as unknown as Record<string, unknown>)[name] = value;
            }
        }
        this.#applyTheme();
        this.#applyColors();
        // The page's own `data-theme` is what the chat follows when it has no `theme` of its own.
        this.#pageThemeWatch = new MutationObserver(() => this.#schedule());
        this.#pageThemeWatch.observe(document.documentElement, { attributes: true, attributeFilter: ['data-theme'] });
        this.#schedule();
    }

    disconnectedCallback() {
        this.#pageThemeWatch?.disconnect();
        this.#pageThemeWatch = null;
        // A move (`appendChild` of an element already in the page) disconnects and connects in one task; only an element that stays out is taken down.
        queueMicrotask(() => {
            if (this.isConnected) return;
            this.#root?.unmount();
            this.#root = null;
        });
    }

    attributeChangedCallback(name: string) {
        if (name === 'theme') this.#applyTheme();
        if (name === 'locale') void this.#i18n?.changeLanguage(this.#language());
        this.#schedule();
    }

    #language(): ElementLanguage {
        return languageOf(this.getAttribute('locale')) ?? languageOf(document.documentElement.lang) ?? 'en';
    }

    /** `theme` is stamped as `data-theme` on the element, which the kit's tokens read at any depth; without it the element leaves `data-theme` as the page set it. */
    #applyTheme() {
        const own = themeOf(this.getAttribute('theme'));
        if (own !== null) {
            this.setAttribute('data-theme', own);
            this.#stampedTheme = true;
        } else if (this.#stampedTheme) {
            this.removeAttribute('data-theme');
            this.#stampedTheme = false;
        }
    }

    /** What the chat's own JavaScript is told (Markdown draws a diagram in the theme it is shown in): the attribute, else the nearest `data-theme`, else the kit's default. */
    #theme(): ResolvedTheme {
        const near = this.closest('[data-theme]')?.getAttribute('data-theme');
        return themeOf(this.getAttribute('theme')) ?? themeOf(near) ?? DEFAULT_THEME;
    }

    #applyColors() {
        for (const name of this.#colorNames) if (!(name in this.#colors)) this.style.removeProperty(name);
        for (const [name, value] of Object.entries(this.#colors)) this.style.setProperty(name, value);
        this.#colorNames = new Set(Object.keys(this.#colors));
    }

    /** Draw once however many things were set in this task. */
    #schedule() {
        if (this.#scheduled) return;
        this.#scheduled = true;
        queueMicrotask(() => {
            this.#scheduled = false;
            this.#render();
        });
    }

    #render() {
        if (!this.isConnected) return;
        this.#root ??= createRoot(this);
        const transport = this.#transport;
        if (transport === undefined) {
            this.#root.render(null);
            return;
        }
        if (this.#i18n === null) {
            this.#i18n = createInstance();
            void this.#i18n.init({ resources: elementResources, lng: this.#language(), fallbackLng: 'en', interpolation: { escapeValue: false }, initAsync: false });
        }
        const theme = this.#theme();
        if (this.#themeContext?.theme !== theme) {
            this.#themeContext = { preference: theme, theme, setPreference: () => {}, toggleTheme: () => {} };
        }
        this.#root.render(
            <I18nextProvider i18n={this.#i18n}>
                <ThemeContext.Provider value={this.#themeContext}>
                    <ShortcutProvider>
                        <ChatHostContext.Provider value={this.#host}>
                            <ChatTransportContext.Provider value={transport}>
                                <AIChat
                                    embedded={this.hasAttribute('embedded')}
                                    autoFocus={this.hasAttribute('autofocus')}
                                    selectedFileUuid={this.getAttribute('selected-file-uuid') ?? undefined}
                                />
                            </ChatTransportContext.Provider>
                        </ChatHostContext.Provider>
                    </ShortcutProvider>
                </ThemeContext.Provider>
            </I18nextProvider>,
        );
    }
}

declare global {
    interface HTMLElementTagNameMap {
        'ai-chat': AiChatElement;
    }
}

/**
 * Register the element, as `<ai-chat>` or under another `name`. Calling it
 * again with a name it already holds is fine (it gives the class back); a name
 * somebody else registered is an error, said by name. Each name gets a class
 * of its own, since a class can be registered once.
 */
export const defineAiChatElement = (name: string = AI_CHAT_ELEMENT): CustomElementConstructor => {
    const existing = customElements.get(name);
    if (existing !== undefined) {
        if (existing.prototype instanceof AiChatElement) return existing;
        throw new Error(`<${name}> is already defined by something else; give defineAiChatElement another name`);
    }
    const chatElement = class extends AiChatElement {};
    customElements.define(name, chatElement);
    return chatElement;
};
