import type { ReactNode } from 'react';
import { ChatHostContext, type ChatHost } from '../chatHost';
import { ChatTransportContext, type ChatTransport } from '../chatTransport';
import { fakeChatHost } from './fakeChatHost';
import { fakeChatTransport } from './fakeChatTransport';

/** `children` inside a host and a transport: the test's own, or `fakeChatHost()` and `fakeChatTransport()`. */
export const WithChatHost = ({
    host = fakeChatHost(),
    transport = fakeChatTransport(),
    children,
}: { host?: ChatHost; transport?: ChatTransport; children: ReactNode }) => (
    <ChatHostContext.Provider value={host}>
        <ChatTransportContext.Provider value={transport}>{children}</ChatTransportContext.Provider>
    </ChatHostContext.Provider>
);
