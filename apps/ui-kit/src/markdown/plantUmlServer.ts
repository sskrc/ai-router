import { createContext } from 'react';

/**
 * Where the PlantUML diagrams of a document are drawn. PlantUML renders on a
 * server, and the document's text is the address: so the app that shows the
 * Markdown decides which server, if any (RAG-System's administrator sets it,
 * `contexts/ConfigProvider.tsx` hands it in), and the preview only asks.
 */
export type PlantUmlServer =
    /** The settings have not arrived: draw nothing yet, and do not say there is no server. */
    | { status: 'loading' }
    /** Cleared to draw; `url` is the server's address, the encoded diagram goes after it. */
    | { status: 'ready'; url: string }
    /** No server to send a diagram to: the preview shows why, and the source. */
    | { status: 'unavailable'; reason: 'disabled' | 'unconfigured' };

/** With no app to say otherwise, there is no server: nothing a document says is sent anywhere. */
export const PlantUmlServerContext = createContext<PlantUmlServer>({ status: 'unavailable', reason: 'unconfigured' });
