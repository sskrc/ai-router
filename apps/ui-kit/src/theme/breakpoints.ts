/**
 * The widths the layout changes at.
 *
 * There were three, and they had drifted apart rather than been chosen: the
 * role tokens and the swipe navigation switched at 768, `SharedView` called
 * `useIsMobile(900)` with no CSS rule at 900 to match it, and the explorer and
 * the photo view used 1024. Between 768 and 1024 the app therefore disagreed
 * with itself — `--pad-section` had already collapsed to its narrow value
 * while `FileExplorer` still believed it was on a phone.
 *
 * Two now, by what they mean:
 *
 *   COMPACT  the chrome tightens: role tokens, swipe navigation, sheets.
 *            (A short screen does the same -- see HEIGHT below.)
 *   WIDE     a layout that needs room for a sidebar *next to* content gives up
 *            and stacks (the explorer, the photo selection toolbar, the
 *            editor's toolbar).
 *
 * CSS cannot read a custom property inside `@media`, so these numbers exist
 * twice — here and as literals in index.css. `breakpoints.test.ts` asserts the
 * two copies agree, which is the only thing that keeps them from drifting
 * again.
 */
export const BREAKPOINT = {
    /** Phone-ish. `useIsMobile()`'s default, and the media query the role tokens use. */
    COMPACT: 768,
    /** Tablet-ish: too narrow for a side-by-side layout. */
    WIDE: 1024,
} as const;

export type BreakpointName = keyof typeof BREAKPOINT;

/** `(max-width: Npx)`, for `matchMedia`. */
export const below = (name: BreakpointName): string => `(max-width: ${BREAKPOINT[name]}px)`;

/**
 * The height the layout changes at.
 *
 * A separate axis from the widths above, and deliberately so -- this table
 * said "two widths" and meant it until 2026-09-23, when measuring a phone on
 * its side showed what the omission cost. At 844x390 no width rule fires:
 * 844 is past COMPACT and past WIDE, so the photo and chat views stay on
 * their desktop branch while the window is 390px tall. The chrome was taking
 * 44-51% of the screen there and nothing done to the width rules could reach
 * it -- the file list showed 3 of 37 rows.
 *
 * One number, and it only ever turns on the *compact chrome* -- the rules
 * that trade header height for content. Layout that reflows because a screen
 * is narrow (a grid dropping to one column) must not read this: a short
 * screen is usually a wide one.
 */
export const HEIGHT = {
    /** Landscape phone. Below this, the chrome tightens as if COMPACT. */
    SHORT: 480,
} as const;

export type HeightName = keyof typeof HEIGHT;

/** `(max-height: Npx)`, for `matchMedia`. */
export const shorterThan = (name: HeightName): string => `(max-height: ${HEIGHT[name]}px)`;

/**
 * The one condition that means "tighten the chrome", for `matchMedia`.
 *
 * The same string `index.css` uses as the prelude of every compact-chrome
 * block, so the JS branches and the stylesheet cannot disagree about which
 * screens are compact. `breakpoints.test.ts` holds the two copies together.
 */
export const COMPACT_CHROME = `${below('COMPACT')}, ${shorterThan('SHORT')}`;

/**
 * Widths measured against an *element*, not the viewport.
 *
 * A preview lives inside an overlay, a sidebar or a shared-link page, so how
 * much room it has is not what `window.innerWidth` says. These are a separate
 * axis from BREAKPOINT above and must not be merged into it: the same viewer
 * is wide on a phone in fullscreen and narrow on a desktop in a side panel.
 *
 * They were three copies of 720 when this table was written -- `useElementWidth`
 * had the named one, `VideoPlayer` and `AudioAnalysisPlayer` each declared a
 * local `const BREAKPOINT = 720` (shadowing the name this module exports), and
 * `ScratchPreview` compared against the literal. `breakpoints.test.ts` now
 * fails on a width compared against a raw number.
 *
 * FILE_LIST_* are read by `@container file-list` in index.css and by nothing
 * in TypeScript. They are declared here anyway, because "every width the
 * layout changes at, in one place" is what this module is for, and the test
 * holds the stylesheet to them.
 */
export const CONTAINER = {
    /** A viewer's own root: below this the side panel becomes a drawer. */
    VIEWER_NARROW: 720,
    /** The file list drops the Kind column. */
    FILE_LIST_NARROW: 700,
    /** ...and then the Modified column. */
    FILE_LIST_TIGHT: 560,
} as const;
