import type { MermaidRenderRequest } from './protocol';

/** The two calls of mermaid's API that the frame uses. */
export interface MermaidApi {
    initialize: (config: Record<string, unknown>) => void;
    render: (id: string, chart: string) => Promise<{ svg: string }>;
}

/**
 * Draws one chart. The settings are the frame's own, not the request's: only
 * the palette comes from the app, and `securityLevel` stays 'strict'
 * whatever the app asks.
 */
export const renderChart = async (mermaid: MermaidApi, request: MermaidRenderRequest): Promise<string> => {
    mermaid.initialize({
        startOnLoad: false,
        theme: 'base',
        themeVariables: request.themeVariables,
        securityLevel: 'strict',
        // Without this a chart that fails to parse leaves mermaid's own
        // "Syntax error in text" picture in <body>, one per try. The error
        // goes back to the app, which shows it with the chart.
        suppressErrorRendering: true,
        flowchart: { htmlLabels: false },
        sequence: { useMaxWidth: true },
        gantt: { useMaxWidth: true },
    });
    const id = `mermaid-${request.id}`;
    try {
        return (await mermaid.render(id, request.chart)).svg;
    } finally {
        // mermaid lays the chart out in a scratch element on <body> and
        // removes it itself only on the paths it expects to fail.
        document.getElementById(`d${id}`)?.remove();
        document.getElementById(id)?.remove();
    }
};
