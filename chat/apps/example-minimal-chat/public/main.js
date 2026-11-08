// Importing the one-file build registers <ai-chat>; the page's HTML holds the tag.
import './chat-ui/ai-chat.bundle.js';
import { httpTransport } from './chatTransport.js';

const chat = document.getElementById('chat');
// What the chat is given: how to reach this app's server. The chat makes no request of its own.
chat.transport = httpTransport();
// "Run everything without asking" is not offered: this app's tool changes data. Its tools are named in the words the
// person reads ("What it can do", a call's line). And that is all this app says of itself: it gives none of the pieces
// an app with files may give (a viewer, a picker of a place, its jobs …), so the notes its tool points at are shown by
// their names and open nothing, and nothing is offered to be saved into it.
chat.host = {
  fullAccessEnabled: false,
  tools: {
    save_note: {
      class: 'edit_text',
      labels: { en: 'Save a note', ja: 'メモを保存' },
      descriptions: { en: 'Saves a note for you, after you approve it.', ja: 'あなたが承認したあと、メモを保存します。' },
    },
    list_notes: {
      class: 'read',
      labels: { en: 'List the notes', ja: 'メモの一覧' },
      descriptions: { en: 'Lists the titles of the notes you saved.', ja: '保存したメモの題を並べます。' },
    },
  },
};
