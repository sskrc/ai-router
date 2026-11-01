import type { Options } from 'react-markdown';
import remarkGfm from 'remark-gfm';
import remarkCjkFriendly from 'remark-cjk-friendly';
import remarkCjkFriendlyGfmStrikethrough from 'remark-cjk-friendly-gfm-strikethrough';
import remarkMath from 'remark-math';
import remarkEmoji from 'remark-emoji';
import remarkDirective from 'remark-directive';
import { remarkGrowiAlerts, remarkGrowiDirectives, remarkGrowiWikiLinks } from './growiRemarkPlugins';

/**
 * The remark side of every Markdown surface (GrowiMarkdownPreview: the AI
 * chat, the Markdown editor's preview, notebook cells). Kept here, not inline
 * in the component, so the tests parse with exactly this list.
 *
 * The two cjk-friendly plugins go after remark-gfm, which is where they hook
 * in. Without them CommonMark does not close `**「…」**と`: the closing run
 * has punctuation inside and a letter outside, so it is not right-flanking,
 * and the asterisks are printed. Japanese puts a letter after a closing
 * bracket all the time. The same rule decides `~~`.
 */
export const GROWI_REMARK_PLUGINS: NonNullable<Options['remarkPlugins']> = [
    remarkDirective,
    remarkGrowiDirectives,
    remarkGfm,
    remarkCjkFriendly,
    remarkCjkFriendlyGfmStrikethrough,
    remarkMath,
    remarkEmoji,
    remarkGrowiAlerts,
    remarkGrowiWikiLinks,
];
