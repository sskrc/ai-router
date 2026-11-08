// Importing the one-file build registers <ai-chat>; the page's HTML holds the tag.
import './chat-ui/ai-chat.bundle.js';
import { httpTransport } from './chatTransport.js';

const chat = document.getElementById('chat');
// What the chat is given: how to reach this app's server. The chat makes no request of its own.
chat.transport = httpTransport();
// "Run everything without asking" is not offered: this app's tool changes data. And that is all this app says of
// itself: it gives none of the pieces an app with files may give (a viewer, a picker of a place, its jobs …), so the
// notes its tool points at are shown by their names and open nothing, and nothing is offered to be saved into it.
chat.host = { fullAccessEnabled: false };
