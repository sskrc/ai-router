import mermaid from 'mermaid';
import { startFrame } from './frame';

/**
 * The script of public/mermaid-frame.html: mermaid, bundled whole into one
 * classic script (vite.config.ts mermaidFramePlugin, libs/mermaid-frame/).
 * The page that loads it carries the CSP that keeps the chart from reaching
 * anything but the app (protocol.ts). What it does, and when it stays idle,
 * is in frame.ts.
 */

// The URL's origin, which is the app's even when the document is opaque.
startFrame(window, window.location.origin, mermaid);
