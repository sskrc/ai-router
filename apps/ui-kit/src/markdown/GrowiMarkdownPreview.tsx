/// <reference path="./plantuml-encoder.d.ts" />
import React, { useContext, useEffect, useMemo, useRef, useState } from 'react';
import { useTranslation } from 'react-i18next';
import ReactMarkdown, { defaultUrlTransform, type Components, type UrlTransform } from 'react-markdown';
import rehypeKatex from 'rehype-katex';
import rehypeRaw from 'rehype-raw';
import rehypeSanitize from 'rehype-sanitize';
import katex from 'katex';
import type { HLJSApi } from 'highlight.js';
import { Check, Copy, Info, Lightbulb, Maximize2, MessageSquareWarning, OctagonAlert, TriangleAlert } from 'lucide-react';
import type { LucideIcon } from 'lucide-react';
import { encode as encodePlantUml } from 'plantuml-encoder';
import ServiceUnavailableNotice from '../components/ServiceUnavailableNotice';
import MediaLightbox from '../components/MediaLightbox';
import ZoomableImage from '../components/ZoomableImage';
import { copyTextToClipboard } from '../utils/clipboard';
import type { AlertType } from './growiRemarkPlugins';
import { isLocalImageSrc, withoutDisallowedSvgResources } from './imagePolicy';
import { PlantUmlServerContext } from './plantUmlServer';
import { sanitizeMermaidSvg } from './mermaidSvg';
import { renderMermaid } from './mermaidFrameClient';
import { sanitizeSchema } from './markdownSanitizeSchema';
import { GROWI_REMARK_PLUGINS } from './remarkPipeline';
import '../vendor/katex.css';
import { schemeOfTheme, useTheme, type ColorScheme, type ResolvedTheme } from '../theme';

/**
 * Which theme this document is rendered against.
 *
 * Only the diagram palettes below read it - mermaid lays out in JS and cannot
 * see a custom property. Everything else in the document takes its colors from
 * the cascade, because an explicit variant stamps `data-theme` on the wrapper
 * and `[data-theme]` matches at any depth.
 */
type MarkdownVariant = ResolvedTheme;

interface GrowiMarkdownPreviewProps {
    content: string;
    /**
     * Omit to follow the app theme. Pass a value only where the surface is
     * deliberately theme-independent (the text editor's document preview, for
     * instance, stays light the way a printed page would).
     */
    variant?: MarkdownVariant;
    className?: string;
    /**
     * Rewrite LaTeX-style \(..\) / \[..\] delimiters to remark-math's $..$ /
     * $$..$$ before parsing. LLM output uses the LaTeX style heavily, so the
     * AI chat opts in; file previews keep the source untouched.
     */
    normalizeMathDelimiters?: boolean;
    /**
     * Resolve a relative URL found in the document (`![](images/a.png)`).
     *
     * A document rendered from a file passes the resolver for the folder that
     * file lives in; without one, a relative image is resolved against the app's
     * own route and simply breaks. The AI chat and the wiki pages have no folder
     * and leave this out.
     *
     * Only image-like URLs are rewritten: a relative `href` is a link to another
     * document, and pointing it at raw bytes would replace navigation with a
     * download.
     */
    resolveAssetUrl?: (reference: string) => string;
    /**
     * Diagrams (Mermaid, PlantUML) and pictures open full screen on a tap, to
     * pinch and drag. The AI chat turns this on: on a phone its column shrinks
     * a chart past reading. An image inside a link stays a link.
     */
    zoomableMedia?: boolean;
    /**
     * Which images the document may load by itself. An image whose URL fails
     * it becomes a link to that URL, a PlantUML diagram whose server fails it
     * shows its source and a link, and a Mermaid diagram loses the references
     * that fail it. The AI chat passes `isLocalImageSrc` (imagePolicy.ts,
     * security-review-2026-10-06.md SR-6); a file preview leaves it out.
     *
     * Pass a module-level function: it keys the memoized components below.
     */
    allowImageSrc?: (src: string) => boolean;
}

interface MermaidDiagramProps {
    chart: string;
    variant: MarkdownVariant;
    zoomable: boolean;
}

interface PlantUmlDiagramProps {
    source: string;
    zoomable: boolean;
}

/** `allowImageSrc` of the document being rendered, for the parts drawn below it. */
const ImageSrcPolicyContext = React.createContext<((src: string) => boolean) | null>(null);

// Code regions that math-delimiter rewriting must leave untouched. Unclosed
// fences (mid-stream chunks) match to the end of the string so their contents
// are never rewritten.
const CODE_SEGMENT_PATTERN = /```[\s\S]*?(?:```|$)|~~~[\s\S]*?(?:~~~|$)|`[^`\n]+`/g;

const convertMathDelimiters = (text: string): string => text
    .replace(/\\\[([\s\S]+?)\\\]/g, (_match, expression: string) => `\n$$\n${expression.trim()}\n$$\n`)
    .replace(/\\\(([^\n]+?)\\\)/g, (_match, expression: string) => `$${expression.trim()}$`);

const normalizeLlmMathDelimiters = (content: string): string => {
    if (!content.includes('\\(') && !content.includes('\\[')) {
        return content;
    }

    CODE_SEGMENT_PATTERN.lastIndex = 0;
    let result = '';
    let cursor = 0;
    let match: RegExpExecArray | null;
    while ((match = CODE_SEGMENT_PATTERN.exec(content)) !== null) {
        result += convertMathDelimiters(content.slice(cursor, match.index));
        result += match[0];
        cursor = match.index + match[0].length;
    }
    result += convertMathDelimiters(content.slice(cursor));
    return result;
};

// GROWI fence info supports ```lang:filename.ext
const parseCodeBlockMeta = (className?: string) => {
    const match = /language-([^\s]+)/.exec(className || '');
    const raw = match?.[1] || '';
    const separatorIndex = raw.indexOf(':');
    return {
        language: (separatorIndex >= 0 ? raw.slice(0, separatorIndex) : raw).toLowerCase(),
        filename: separatorIndex >= 0 ? raw.slice(separatorIndex + 1) : '',
    };
};

const DELIMITED_TABLE_LANGUAGES: Record<string, { delimiter: string; hasHeader: boolean }> = {
    csv: { delimiter: ',', hasHeader: false },
    'csv-h': { delimiter: ',', hasHeader: true },
    tsv: { delimiter: '\t', hasHeader: false },
    'tsv-h': { delimiter: '\t', hasHeader: true },
};

const parseDelimitedTable = (text: string, delimiter: string): string[][] => {
    const rows: string[][] = [];
    let row: string[] = [];
    let field = '';
    let inQuotes = false;

    const pushField = () => {
        row.push(field);
        field = '';
    };
    const pushRow = () => {
        pushField();
        rows.push(row);
        row = [];
    };

    for (let i = 0; i < text.length; i += 1) {
        const char = text[i];
        if (inQuotes) {
            if (char === '"') {
                if (text[i + 1] === '"') {
                    field += '"';
                    i += 1;
                } else {
                    inQuotes = false;
                }
            } else {
                field += char;
            }
        } else if (char === '"' && field === '') {
            inQuotes = true;
        } else if (char === delimiter) {
            pushField();
        } else if (char === '\n') {
            pushRow();
        } else if (char !== '\r') {
            field += char;
        }
    }
    if (field !== '' || row.length > 0) {
        pushRow();
    }

    return rows.filter((cells) => cells.length > 1 || cells[0] !== '');
};

const DelimitedTable: React.FC<{ code: string; delimiter: string; hasHeader: boolean }> = ({ code, delimiter, hasHeader }) => {
    const rows = useMemo(() => parseDelimitedTable(code, delimiter), [code, delimiter]);

    if (rows.length === 0) {
        return null;
    }

    const headerRow = hasHeader ? rows[0] : null;
    const bodyRows = hasHeader ? rows.slice(1) : rows;

    return (
        <table>
            {headerRow && (
                <thead>
                    <tr>
                        {headerRow.map((cell, index) => (
                            <th key={index}>{cell}</th>
                        ))}
                    </tr>
                </thead>
            )}
            <tbody>
                {bodyRows.map((cells, rowIndex) => (
                    <tr key={rowIndex}>
                        {cells.map((cell, cellIndex) => (
                            <td key={cellIndex}>{cell}</td>
                        ))}
                    </tr>
                ))}
            </tbody>
        </table>
    );
};

const ALERT_ICONS: Record<AlertType, LucideIcon> = {
    note: Info,
    tip: Lightbulb,
    important: MessageSquareWarning,
    warning: TriangleAlert,
    caution: OctagonAlert,
};

const ALERT_LABELS: Record<AlertType, string> = {
    note: 'Note',
    tip: 'Tip',
    important: 'Important',
    warning: 'Warning',
    caution: 'Caution',
};

const getAlertType = (className?: string): AlertType | null => {
    const match = /(?:^|\s)growi-md-alert--(note|tip|important|warning|caution)(?:\s|$)/.exec(className || '');
    return (match?.[1] as AlertType | undefined) ?? null;
};

let hljsPromise: Promise<HLJSApi> | null = null;

const loadHighlighter = () => {
    if (!hljsPromise) {
        hljsPromise = import('highlight.js/lib/common').then((mod) => mod.default);
    }
    return hljsPromise;
};

const HighlightedCode: React.FC<{ code: string; language: string }> = ({ code, language }) => {
    const [result, setResult] = useState<{ language: string; html: string } | null>(null);

    useEffect(() => {
        if (!language) return;

        let cancelled = false;

        loadHighlighter()
            .then((hljs) => {
                if (cancelled || !hljs.getLanguage(language)) return;
                setResult({ language, html: hljs.highlight(code, { language, ignoreIllegals: true }).value });
            })
            .catch(() => {
                // highlight.js unavailable — plain rendering below is the fallback
            });

        return () => {
            cancelled = true;
        };
    }, [code, language]);

    if (!language || result?.language !== language) {
        return <code>{code}</code>;
    }

    // highlight.js escapes the source before emitting its span markup.
    return <code className="hljs" dangerouslySetInnerHTML={{ __html: result.html }} />;
};

const MERMAID_FONT_FAMILY = "'Inter', 'Helvetica Neue', Arial, sans-serif";

/**
 * How long a chart must stay unchanged before it is drawn. The chat re-renders
 * on every streamed token and the text editor on every keystroke; each
 * half-written chart is a parse error, and drawing them all is wasted work.
 */
const MERMAID_SETTLE_MS = 250;

/**
 * Keyed by color SCHEME, not by theme: mermaid's palette cannot be derived
 * from the token layer, and a theme added later should inherit the pair that
 * matches which way round it is rather than turn this into a compile error.
 */
const MERMAID_THEME_VARIABLES: Record<ColorScheme, Record<string, string | boolean>> = {
    dark: {
        darkMode: true,
        background: 'transparent',
        fontFamily: MERMAID_FONT_FAMILY,
        // off-scale: mermaid reads this in JS to lay the diagram out; a var() arrives as NaN.
        fontSize: '14px',
        primaryColor: '#312e81',
        primaryTextColor: '#e2e8f0',
        primaryBorderColor: '#6366f1',
        secondaryColor: '#1e293b',
        secondaryTextColor: '#e2e8f0',
        secondaryBorderColor: '#475569',
        tertiaryColor: '#0f172a',
        tertiaryTextColor: '#e2e8f0',
        tertiaryBorderColor: '#334155',
        lineColor: '#94a3b8',
        textColor: '#e2e8f0',
        noteBkgColor: '#334155',
        noteTextColor: '#e2e8f0',
        noteBorderColor: '#475569',
    },
    light: {
        darkMode: false,
        background: 'transparent',
        fontFamily: MERMAID_FONT_FAMILY,
        // off-scale: mermaid reads this in JS to lay the diagram out; a var() arrives as NaN.
        fontSize: '14px',
        primaryColor: '#eef2ff',
        primaryTextColor: '#1f2937',
        primaryBorderColor: '#818cf8',
        secondaryColor: '#f1f5f9',
        secondaryTextColor: '#1f2937',
        secondaryBorderColor: '#cbd5e1',
        tertiaryColor: '#f8fafc',
        tertiaryTextColor: '#1f2937',
        tertiaryBorderColor: '#e2e8f0',
        lineColor: '#64748b',
        textColor: '#1f2937',
        noteBkgColor: '#fef3c7',
        noteTextColor: '#78350f',
        noteBorderColor: '#fcd34d',
    },
};

// The encoded diagram is appended straight onto this, so it must end in `/`.
const withTrailingSlash = (url: string) => (url.endsWith('/') ? url : `${url}/`);

const normalizePlantUmlSource = (source: string) => {
    if (/@start[a-z0-9_]*\b/i.test(source)) {
        return source;
    }

    return `@startuml\n${source}\n@enduml`;
};

const CodeBlockCopyButton: React.FC<{ code: string }> = ({ code }) => {
    const { t } = useTranslation();
    const [copied, setCopied] = useState(false);
    const resetTimerRef = useRef<number | null>(null);

    useEffect(() => () => {
        if (resetTimerRef.current !== null) {
            window.clearTimeout(resetTimerRef.current);
        }
    }, []);

    const handleCopy = async () => {
        const success = await copyTextToClipboard(code);
        if (!success) return;

        setCopied(true);
        if (resetTimerRef.current !== null) {
            window.clearTimeout(resetTimerRef.current);
        }
        resetTimerRef.current = window.setTimeout(() => {
            setCopied(false);
            resetTimerRef.current = null;
        }, 1200);
    };

    return (
        <button
            type="button"
            onClick={() => void handleCopy()}
            className="growi-md-code-copy"
            aria-label={t('preview.markdown.copyCode')}
            title={t('preview.markdown.copyCode')}
        >
            {copied ? <Check size={12} /> : <Copy size={12} />}
        </button>
    );
};

const MermaidDiagram: React.FC<MermaidDiagramProps> = ({ chart, variant, zoomable }) => {
    const { t } = useTranslation();
    const allowImageSrc = useContext(ImageSrcPolicyContext);
    const [svg, setSvg] = useState('');
    const [enlarged, setEnlarged] = useState(false);
    const [error, setError] = useState<string | null>(null);

    useEffect(() => {
        let cancelled = false;

        const render = async () => {
            try {
                // Laid out in a sandboxed frame, not in this window: mermaid
                // fetches a node's `img` while it lays out, ahead of any policy
                // on the finished SVG (SE-3; mermaidFrameClient.ts).
                const svgText = await renderMermaid(chart, MERMAID_THEME_VARIABLES[schemeOfTheme(variant)]);
                if (!cancelled) {
                    // `A@{ img: "https://..." }` and a `style` line can name a
                    // URL, and the picture goes into the app's own DOM. Without
                    // a policy of the caller's (a file's preview), only this
                    // origin, as for the file's own images (SC-67). The frame
                    // draws with img-src data: blob: (SE-3), so a node's image
                    // of this origin does not get this far; the policy stays as
                    // the second layer. The SVG is also cleaned of what can run
                    // before that: the frame's answer is not trusted (47d).
                    setSvg(withoutDisallowedSvgResources(sanitizeMermaidSvg(svgText), allowImageSrc ?? isLocalImageSrc));
                    setError(null);
                }
            } catch (err) {
                if (!cancelled) {
                    setSvg('');
                    setError(err instanceof Error ? err.message : String(err));
                }
            }
        };

        // The previous picture (or error) stays until the new one is ready, so
        // a chart being streamed in does not flash back to the loading line.
        const timer = window.setTimeout(() => void render(), MERMAID_SETTLE_MS);

        return () => {
            cancelled = true;
            window.clearTimeout(timer);
        };
    }, [allowImageSrc, chart, variant]);

    if (error) {
        return (
            <div className="growi-md-mermaid-error">
                <div className="growi-md-mermaid-error-title">{t('preview.markdown.mermaidError')}</div>
                <pre><code>{chart}</code></pre>
                <div className="growi-md-mermaid-error-message">{error}</div>
            </div>
        );
    }

    if (!svg) {
        return <div className="growi-md-mermaid-loading">{t('preview.markdown.mermaidLoading')}</div>;
    }

    if (!zoomable) {
        return (
            <div
                className="growi-md-mermaid"
                dangerouslySetInnerHTML={{ __html: svg }}
            />
        );
    }

    const label = t('preview.markdown.mermaidAlt');
    return (
        <div className="growi-md-zoomable">
            {/* pointer-only: a tap anywhere on the chart; the corner button is
                the same action for the keyboard. A drag that selected text is
                not a tap. */}
            <div
                className="growi-md-mermaid"
                onClick={() => {
                    if (window.getSelection()?.toString()) return;
                    setEnlarged(true);
                }}
                dangerouslySetInnerHTML={{ __html: svg }}
            />
            <button
                type="button"
                className="ui-icon-button ui-icon-button--framed growi-md-zoom"
                onClick={() => setEnlarged(true)}
                title={t('preview.markdown.enlarge')}
                aria-label={`${t('preview.markdown.enlarge')}: ${label}`}
            >
                <Maximize2 size={14} />
            </button>
            {enlarged && <MediaLightbox media={{ kind: 'svg', markup: svg, label }} onClose={() => setEnlarged(false)} />}
        </div>
    );
};

const PlantUmlDiagram: React.FC<PlantUmlDiagramProps> = ({ source, zoomable }) => {
    const { t } = useTranslation();
    const allowImageSrc = useContext(ImageSrcPolicyContext);
    const [failedUrl, setFailedUrl] = useState<string | null>(null);
    // PlantUML renders server-side, so a diagram is only as available as the
    // server. Administrators can point this at their own; on a closed network
    // with none configured the reader gets an explanation and the source, not
    // a broken image. The app says which server (`PlantUmlServerContext`).
    const server = useContext(PlantUmlServerContext);
    const serverUrl = server.status === 'ready' ? withTrailingSlash(server.url) : null;

    const rendered = useMemo(() => {
        if (!serverUrl) return { url: '', error: null };
        try {
            const encoded = encodePlantUml(normalizePlantUmlSource(source));
            return {
                url: `${serverUrl}${encoded}`,
                error: null,
            };
        } catch (err) {
            return {
                url: '',
                error: err instanceof Error ? err.message : String(err),
            };
        }
    }, [source, serverUrl]);
    const imageError = rendered.url !== '' && failedUrl === rendered.url;
    // The diagram's source is the URL: drawing it sends what the document
    // says to that server (security-review-2026-10-06.md SR-6).
    const imageRefused = rendered.url !== '' && allowImageSrc !== null && !allowImageSrc(rendered.url);

    if (server.status === 'loading') return null;

    if (server.status === 'unavailable') {
        return (
            <div className="growi-md-plantuml-error">
                <ServiceUnavailableNotice serviceName={t('externalServices.services.plantuml')} reason={server.reason} compact />
                <pre><code>{source}</code></pre>
            </div>
        );
    }

    if (rendered.error || imageError) {
        return (
            <div className="growi-md-plantuml-error">
                <div className="growi-md-plantuml-error-title">{t('preview.markdown.plantUmlError')}</div>
                <pre><code>{source}</code></pre>
                {rendered.error && <div className="growi-md-plantuml-error-message">{rendered.error}</div>}
                {rendered.url && (
                    <a href={rendered.url} target="_blank" rel="noopener noreferrer">
                        {t('preview.markdown.openPlantUml')}
                    </a>
                )}
            </div>
        );
    }

    if (imageRefused) {
        return (
            <div className="growi-md-plantuml-error">
                <div className="growi-md-plantuml-error-title">{t('preview.markdown.plantUmlExternal')}</div>
                <pre><code>{source}</code></pre>
                <a href={rendered.url} target="_blank" rel="noopener noreferrer">
                    {t('preview.markdown.openPlantUml')}
                </a>
            </div>
        );
    }

    if (zoomable) {
        return (
            <figure className="growi-md-plantuml">
                <ZoomableImage src={rendered.url} alt={t('preview.markdown.plantUmlAlt')} loading="lazy" onError={() => setFailedUrl(rendered.url)} />
            </figure>
        );
    }

    return (
        <figure className="growi-md-plantuml">
            <img
                src={rendered.url}
                alt={t('preview.markdown.plantUmlAlt')}
                loading="lazy"
                onError={() => setFailedUrl(rendered.url)}
            />
        </figure>
    );
};

const KatexBlock: React.FC<{ expression: string }> = ({ expression }) => {
    const rendered = useMemo(() => {
        try {
            return {
                html: katex.renderToString(expression, {
                    displayMode: true,
                    throwOnError: false,
                    trust: false,
                }),
                error: null,
            };
        } catch (err) {
            return {
                html: '',
                error: err instanceof Error ? err.message : String(err),
            };
        }
    }, [expression]);

    if (rendered.error) {
        return (
            <pre className="growi-md-katex-error">
                <code>{expression}</code>
            </pre>
        );
    }

    return (
        <div
            className="growi-md-katex-block"
            dangerouslySetInnerHTML={{ __html: rendered.html }}
        />
    );
};

const CodeBlock: React.FC<{ className?: string; children: React.ReactNode; variant: MarkdownVariant; zoomable: boolean }> = ({ className, children, variant, zoomable }) => {
    const code = String(children).replace(/\n$/, '');
    const { language, filename } = parseCodeBlockMeta(className);
    const isSingleLine = !code.includes('\n');

    if (language === 'mermaid') {
        return <MermaidDiagram chart={code} variant={variant} zoomable={zoomable} />;
    }

    if (['plantuml', 'puml', 'uml'].includes(language)) {
        return <PlantUmlDiagram source={code} zoomable={zoomable} />;
    }

    if (['math', 'katex'].includes(language)) {
        return <KatexBlock expression={code} />;
    }

    const delimitedTable = DELIMITED_TABLE_LANGUAGES[language];
    if (delimitedTable) {
        return <DelimitedTable code={code} delimiter={delimitedTable.delimiter} hasHeader={delimitedTable.hasHeader} />;
    }

    // A filename always warrants the header bar, even for one-liners.
    const compact = isSingleLine && !filename;

    return (
        <div className={`growi-md-code-block${compact ? ' growi-md-code-block--single-line' : ''}`}>
            {!compact && (
                <div className="growi-md-code-header">
                    {filename ? (
                        <span className="growi-md-code-filename">{filename}</span>
                    ) : (
                        <span className="growi-md-code-language">{language || 'text'}</span>
                    )}
                    <CodeBlockCopyButton code={code} />
                </div>
            )}
            {compact && <CodeBlockCopyButton code={code} />}
            <pre>
                <HighlightedCode code={code} language={language} />
            </pre>
        </div>
    );
};

/** True inside a link, where an image keeps the link instead of opening the lightbox. */
const InsideLinkContext = React.createContext(false);

const MarkdownLink: React.FC<React.ComponentProps<'a'> & { node?: unknown }> = ({ node, children, ...props }) => {
    void node; // keep react-markdown's hast node off the DOM element
    return (
        <a {...props}>
            <InsideLinkContext.Provider value={true}>{children}</InsideLinkContext.Provider>
        </a>
    );
};

/**
 * A picture `allowImageSrc` refused, as a link to it: nothing is fetched until
 * the reader opens it. Inside a link it is only the text, since the link is
 * already there.
 */
const RefusedMarkdownImage: React.FC<{ src: string; alt?: string }> = ({ src, alt }) => {
    const { t } = useTranslation();
    const insideLink = useContext(InsideLinkContext);
    const title = t('preview.markdown.externalImage', { url: src });
    if (insideLink) return <span title={title}>{alt || src}</span>;
    return (
        <a href={src} target="_blank" rel="noopener noreferrer" title={title}>
            {alt || src}
        </a>
    );
};

/**
 * A picture in the document: refused by `allowImageSrc` it becomes a link,
 * with `zoomableMedia` it opens in the lightbox.
 */
const MarkdownImage: React.FC<React.ComponentProps<'img'> & { node?: unknown; zoomable: boolean }> = ({ node, src, alt, zoomable, ...props }) => {
    void node;
    const insideLink = useContext(InsideLinkContext);
    const allowImageSrc = useContext(ImageSrcPolicyContext);
    if (typeof src === 'string' && src && allowImageSrc && !allowImageSrc(src)) {
        return <RefusedMarkdownImage src={src} alt={alt} />;
    }
    if (!zoomable || insideLink || typeof src !== 'string' || !src) return <img src={src} alt={alt} {...props} />;
    return (
        <ZoomableImage
            src={src}
            alt={alt ?? ''}
            loading={props.loading === 'eager' ? 'eager' : 'lazy'}
            imageClassName={props.className}
            imageStyle={props.style}
        />
    );
};

type MarkdownImageProps = React.ComponentProps<'img'> & { node?: unknown };
const ZoomableMarkdownImage: React.FC<MarkdownImageProps> = (props) => <MarkdownImage {...props} zoomable />;
const PlainMarkdownImage: React.FC<MarkdownImageProps> = (props) => <MarkdownImage {...props} zoomable={false} />;

const GrowiMarkdownPreview: React.FC<GrowiMarkdownPreviewProps> = ({ content, variant, className, normalizeMathDelimiters = false, resolveAssetUrl, zoomableMedia = false, allowImageSrc }) => {
    const { theme } = useTheme();
    const resolvedVariant = variant ?? theme;
    const processedContent = useMemo(
        () => (normalizeMathDelimiters ? normalizeLlmMathDelimiters(content) : content),
        [content, normalizeMathDelimiters],
    );
    // `defaultUrlTransform` stays in the chain either way: it is what drops
    // `javascript:` and friends, and this only changes which URL it is given.
    const urlTransform = useMemo<UrlTransform>(
        () => (url, key) => (
            resolveAssetUrl && key !== 'href'
                ? defaultUrlTransform(resolveAssetUrl(url))
                : defaultUrlTransform(url)
        ),
        [resolveAssetUrl],
    );

    // Built once per variant rather than on every render: react-markdown uses
    // these as component TYPES, and a new function each render remounted every
    // code block - re-running mermaid, and closing a diagram's lightbox the
    // moment anything above the document re-rendered.
    const components = useMemo<Components>(() => ({
        div({ node, className, children, ...props }) {
            void node; // keep react-markdown's hast node off the DOM element
            const alertType = getAlertType(className);
            if (!alertType) {
                return <div className={className} {...props}>{children}</div>;
            }

            const AlertIcon = ALERT_ICONS[alertType];
            const customLabel = (props as Record<string, unknown>)['data-alert-label'];
            return (
                <div className={className}>
                    <div className="growi-md-alert-heading">
                        <AlertIcon size={15} aria-hidden="true" />
                        {typeof customLabel === 'string' && customLabel ? customLabel : ALERT_LABELS[alertType]}
                    </div>
                    {children}
                </div>
            );
        },
        pre({ children }) {
            const child = React.Children.toArray(children)[0] as React.ReactElement | undefined;
            if (React.isValidElement(child)) {
                const props = child.props as { className?: string; children?: React.ReactNode; node?: { tagName?: string } };
                if (props.node?.tagName !== 'code') {
                    return (
                        <pre>
                            {children}
                        </pre>
                    );
                }

                return (
                    <CodeBlock className={props.className} variant={resolvedVariant} zoomable={zoomableMedia}>
                        {props.children}
                    </CodeBlock>
                );
            }

            return (
                <pre>
                    {children}
                </pre>
            );
        },
        code({ className, children, ...props }) {
            return (
                <code className={className} {...props}>
                    {children}
                </code>
            );
        },
        ...(zoomableMedia || allowImageSrc
            ? { a: MarkdownLink, img: zoomableMedia ? ZoomableMarkdownImage : PlainMarkdownImage }
            : {}),
    }), [allowImageSrc, resolvedVariant, zoomableMedia]);

    return (
        // `data-theme` only when a caller overrode the app theme: the attribute
        // matches at any depth, so stamping it re-points every token inside -
        // the --md-* aliases, the syntax colors, borders - in one move. Left
        // off otherwise so the document simply inherits.
        <div
            className={`markdown-content growi-markdown${className ? ` ${className}` : ''}`}
            {...(variant ? { 'data-theme': variant } : {})}
        >
            <ImageSrcPolicyContext.Provider value={allowImageSrc ?? null}>
                <ReactMarkdown
                    urlTransform={urlTransform}
                    remarkPlugins={GROWI_REMARK_PLUGINS}
                    rehypePlugins={[rehypeRaw, [rehypeSanitize, sanitizeSchema], rehypeKatex]}
                    components={components}
                >
                    {processedContent}
                </ReactMarkdown>
            </ImageSrcPolicyContext.Provider>
        </div>
    );
};

export default GrowiMarkdownPreview;
