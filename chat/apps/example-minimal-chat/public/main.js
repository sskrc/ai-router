// Importing the one-file build registers <ai-chat>; the page's HTML holds the tag.
import './chat-ui/ai-chat.bundle.js';
import { httpTransport } from './chatTransport.js';

const chat = document.getElementById('chat');
// What the chat is given: how to reach this app's server. The chat makes no request of its own.
chat.transport = httpTransport();
// "Run everything without asking" is not offered: this app's tool changes data.
chat.host = { fullAccessEnabled: false };
