/** A time the router gave in milliseconds, as the page's language writes a date and a time. */
export const whenText = (ms: number | null, language: string): string => (ms === null ? '' : new Date(ms).toLocaleString(language, { dateStyle: 'medium', timeStyle: 'short' }))

/** How long ago, in the words of the largest unit that is not zero (`3 min`), for "last used". */
export const agoSeconds = (ms: number, now: number): number => Math.max(0, Math.floor((now - ms) / 1000))
