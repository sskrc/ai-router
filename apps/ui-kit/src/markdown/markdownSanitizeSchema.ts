import { defaultSchema } from 'rehype-sanitize';
import type { Options as RehypeSanitizeOptions } from 'rehype-sanitize';
import { markdownClassNamePattern } from './markdownClasses';

const MEDIA_SOURCE_TAGS: ReadonlySet<string> = new Set(['picture', 'source']);

const attributesWithoutMediaSources = Object.fromEntries(
    Object.entries(defaultSchema.attributes ?? {}).filter(([name]) => !MEDIA_SOURCE_TAGS.has(name)),
);

/**
 * What raw HTML in a document may contain, for every place a Markdown document
 * is drawn (the AI chat's replies, the tool trace, a sub-agent's report, the
 * .md and notebook previews).
 *
 * `picture` and `source` are not in the table (SD-5, security-review-2026-10-10.md).
 * `<source srcset>` is an image address the document's image policy never sees:
 * the policy (`allowImageSrc`, the asset resolver) is applied to `<img src>`, and
 * an `<img>` inside `<picture>` is drawn from the `srcset` first. Taking the two
 * tags out leaves the `<img>`, which the policy does see. No element in the table
 * may carry `srcSet`; `markdownSanitizeSchema.test.ts` checks that.
 */
export const sanitizeSchema: RehypeSanitizeOptions = {
    ...defaultSchema,
    tagNames: Array.from(new Set([
        ...(defaultSchema.tagNames || []),
        'button',
        'figcaption',
        'figure',
        'mark',
        'small',
    ])).filter((name) => !MEDIA_SOURCE_TAGS.has(name)),
    attributes: {
        ...attributesWithoutMediaSources,
        '*': [
            ...(defaultSchema.attributes?.['*'] || []),
            'data*',
            'role',
            // Only classes the document's own stylesheet styles (SC-71).
            ['className', markdownClassNamePattern],
        ],
        a: [
            ...(defaultSchema.attributes?.a || []),
            ['target', '_blank', '_self', '_parent', '_top'],
            ['rel', 'noopener', 'noreferrer', 'nofollow', 'ugc'],
        ],
        button: [
            'ariaDescribedBy',
            'ariaLabel',
            'ariaLabelledBy',
            ['disabled', true],
            ['type', 'button', 'submit', 'reset'],
        ],
        img: [
            ...(defaultSchema.attributes?.img || []),
            'loading',
        ],
        td: [
            ...(defaultSchema.attributes?.td || []),
            ['align', 'left', 'center', 'right'],
        ],
        th: [
            ...(defaultSchema.attributes?.th || []),
            ['align', 'left', 'center', 'right'],
        ],
    },
    protocols: {
        ...defaultSchema.protocols,
        href: Array.from(new Set([...(defaultSchema.protocols?.href || []), 'tel'])),
    },
};
