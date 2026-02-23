export interface User {
  id: string;
  username: string;
  email: string;
  avatar_url?: string;
  about?: string;
  last_seen?: string;
  is_online: boolean;
}

export interface AuthResponse {
  token: string;
  user: User;
}

export interface Chat {
  id: string;
  name?: string;
  is_group: boolean;
  avatar_url?: string;
  created_at: string;
  members: User[];
  last_message?: Message;
  unread_count: number;
}

export interface Message {
  id: string;
  chat_id: string;
  sender: User;
  content?: string;
  message_type: 'text' | 'image' | 'file' | 'audio';
  file_url?: string;
  reply_to?: Message;
  is_edited: boolean;
  is_deleted: boolean;
  statuses: MessageStatus[];
  created_at: string;
  updated_at: string;
}

export interface MessageStatus {
  user_id: string;
  status: 'sent' | 'delivered' | 'seen';
  updated_at: string;
}

export type WsEvent =
  | { type: 'NewMessage'; data: Message }
  | { type: 'MessageEdited'; data: { message_id: string; content: string; chat_id: string } }
  | { type: 'MessageDeleted'; data: { message_id: string; chat_id: string } }
  | { type: 'MessageStatus'; data: { message_id: string; user_id: string; status: string; chat_id: string } }
  | { type: 'UserOnline'; data: { user_id: string } }
  | { type: 'UserOffline'; data: { user_id: string; last_seen: string } }
  | { type: 'UserTyping'; data: { user_id: string; chat_id: string; is_typing: boolean } }
  | { type: 'Pong' };
