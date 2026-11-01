// One import registers <ai-chat>; the page's HTML holds the tag.
import '../../dist/register.js';
import { scriptedTransport } from './scriptedTransport.js';

// What the chat is given: how to reach its server. Here the server is a script
// (scriptedTransport.js), so the page needs no back end.
const chat = document.getElementById('chat');
chat.transport = scriptedTransport();

// What an app adds of the host (everything it leaves out is the package's
// `standaloneChatHost`): here nothing but the choice of full access being off.
chat.host = { fullAccessEnabled: false };

// Kept for ../check.mjs, which puts a second <ai-chat> in the page with a
// server of its own.
globalThis.scriptedTransport = scriptedTransport;
