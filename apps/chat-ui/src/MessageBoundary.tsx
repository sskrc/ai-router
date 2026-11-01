import { Component, type ErrorInfo, type ReactNode } from 'react';
import MessageFailed from './MessageFailed';

/**
 * One message that cannot be drawn is a line that says so, not a chat that is gone.
 *
 * What a message holds is what a model wrote, a search brought or an MCP server
 * returned, and the parts that draw it (Markdown, pictures, tool traces) are the app's
 * and its transport's: a throw from one of them unmounts the whole tree, and the
 * conversation that holds the message does it again each time it is opened
 * (ai-router-security-review-2026-11-01.md RS-24). The other messages stay.
 */
export class MessageBoundary extends Component<{ children: ReactNode }, { failed: boolean }> {
    state = { failed: false };

    static getDerivedStateFromError(): { failed: boolean } {
        return { failed: true };
    }

    componentDidCatch(error: Error, info: ErrorInfo): void {
        console.error('a message could not be drawn', error, info.componentStack);
    }

    render(): ReactNode {
        return this.state.failed ? <MessageFailed /> : this.props.children;
    }
}
