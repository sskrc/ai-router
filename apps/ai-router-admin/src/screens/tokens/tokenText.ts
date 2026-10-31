/** A time the router gave in milliseconds, as the page's language writes a date and a time. */
export const whenText = (ms: number | null, language: string): string => (ms === null ? '' : new Date(ms).toLocaleString(language, { dateStyle: 'medium', timeStyle: 'short' }))
