import { Injectable, signal } from '@angular/core';
import { Subject } from 'rxjs';
import { WsEvent } from '../models';
import { AuthService } from './auth.service';

@Injectable({ providedIn: 'root' })
export class WsService {
  private ws: WebSocket | null = null;
  private pingInterval: any;
  messages$ = new Subject<WsEvent>();
  connected = signal(false);

  constructor(private authService: AuthService) {}

  connect() {
    if (this.ws?.readyState === WebSocket.OPEN) return;
    const token = this.authService.token();
    if (!token) return;

    const protocol = window.location.protocol === 'https:' ? 'wss:' : 'ws:';
    const host = window.location.host;
    this.ws = new WebSocket(`${protocol}//${host}/ws?token=${token}`);

    this.ws.onopen = () => {
      this.connected.set(true);
      this.startPing();
    };

    this.ws.onmessage = (event) => {
      try {
        const msg: WsEvent = JSON.parse(event.data);
        this.messages$.next(msg);
      } catch {}
    };

    this.ws.onclose = () => {
      this.connected.set(false);
      clearInterval(this.pingInterval);
      // Reconnect after 3 seconds
      if (this.authService.isLoggedIn()) {
        setTimeout(() => this.connect(), 3000);
      }
    };

    this.ws.onerror = () => {
      this.ws?.close();
    };
  }

  private startPing() {
    clearInterval(this.pingInterval);
    this.pingInterval = setInterval(() => {
      this.send({ type: 'Ping' });
    }, 30000);
  }

  send(msg: any) {
    if (this.ws?.readyState === WebSocket.OPEN) {
      this.ws.send(JSON.stringify(msg));
    }
  }

  sendTyping(chatId: string, isTyping: boolean) {
    this.send({
      type: 'UserTyping',
      data: { user_id: '', chat_id: chatId, is_typing: isTyping }
    });
  }

  disconnect() {
    clearInterval(this.pingInterval);
    this.ws?.close();
    this.ws = null;
  }
}
