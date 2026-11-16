/**
 * The words of this screen that the API, the settings file and the guides call something else. Each is a row of
 * the table on the docs screen (`admin.docs.glossary.<id>`: the screen's word, the name in the API or the
 * settings, and what it means). The API's names are not changed to match the screen: callers depend on them.
 *
 * This table stays the screen's own (not the router's `glossary` page): it is the source of the screen's words, in both
 * languages, and the router's page lists the API's terms with the "on the screen" column left to it.
 */
export const GLOSSARY = ['permit', 'modelSet', 'gpu', 'priority', 'rules', 'backend', 'kind', 'tempFiles', 'parallel', 'accessToken'] as const

export type GlossaryId = (typeof GLOSSARY)[number]

/** The pages the screen makes itself, apart from the documents of the router: one, the table of words (`screen-words` in the address). */
export const DOC_PAGES = ['screenWords'] as const
export type DocPageId = (typeof DOC_PAGES)[number]
