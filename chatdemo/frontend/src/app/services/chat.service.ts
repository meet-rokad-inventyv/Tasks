import { Injectable, signal } from '@angular/core';
import { HttpClient } from '@angular/common/http';
import { Chat, Message } from '../models';
import { tap } from 'rxjs/operators';
import { Observable } from 'rxjs';

@Injectable({ providedIn: 'root' })
export class ChatService {
  chats = signal<Chat[]>([]);
  activeMessages = signal<Message[]>([]);
  activeChatId = signal<string | null>(null);

  constructor(private http: HttpClient) {}

  loadChats() {
    return this.http.get<Chat[]>('/api/chats').pipe(
      tap(chats => this.chats.set(chats))
    );
  }

  createChat(memberIds: string[], name?: string, isGroup = false) {
    return this.http.post<Chat>('/api/chats', { member_ids: memberIds, name, is_group: isGroup }).pipe(
      tap(chat => {
        const existing = this.chats().find(c => c.id === chat.id);
        if (!existing) {
          this.chats.update(chats => [chat, ...chats]);
        }
      })
    );
  }

  getMessages(chatId: string, before?: string): Observable<Message[]> {
    let url = `/api/chats/${chatId}/messages?limit=50`;
    if (before) url += `&before=${before}`;
    return this.http.get<Message[]>(url);
  }

  sendMessage(chatId: string, content?: string, messageType = 'text', fileUrl?: string, replyToId?: string) {
    return this.http.post<Message>(`/api/chats/${chatId}/messages`, {
      content, message_type: messageType, file_url: fileUrl, reply_to_id: replyToId
    });
  }

  editMessage(messageId: string, content: string) {
    return this.http.put(`/api/messages/${messageId}`, { content });
  }

  deleteMessage(messageId: string) {
    return this.http.delete(`/api/messages/${messageId}`);
  }

  markSeen(chatId: string, messageIds: string[]) {
    return this.http.post(`/api/chats/${chatId}/seen`, { message_ids: messageIds });
  }

  searchUsers(q: string) {
    return this.http.get<any[]>(`/api/users/search?q=${encodeURIComponent(q)}`);
  }

  getUser(userId: string) {
    return this.http.get<any>(`/api/users/${userId}`);
  }

  updateChatUnread(chatId: string, count: number) {
    this.chats.update(chats =>
      chats.map(c => c.id === chatId ? { ...c, unread_count: count } : c)
    );
  }

  updateChatLastMessage(chatId: string, message: Message) {
    this.chats.update(chats => {
      const updated = chats.map(c => c.id === chatId ? { ...c, last_message: message } : c);
      return updated.sort((a, b) => {
        const ta = a.last_message?.created_at || a.created_at;
        const tb = b.last_message?.created_at || b.created_at;
        return new Date(tb).getTime() - new Date(ta).getTime();
      });
    });
  }
}
