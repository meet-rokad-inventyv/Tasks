import { Routes } from '@angular/router';
import { authGuard } from './services/auth.guard';

export const routes: Routes = [
  { path: '', redirectTo: '/chat', pathMatch: 'full' },
  {
    path: 'auth',
    loadComponent: () => import('./components/auth/auth.component').then(m => m.AuthComponent)
  },
  {
    path: 'chat',
    loadComponent: () => import('./components/chat/chat-layout.component').then(m => m.ChatLayoutComponent),
    canActivate: [authGuard],
    children: [
      {
        path: ':chatId',
        loadComponent: () => import('./components/chat/chat-window.component').then(m => m.ChatWindowComponent)
      }
    ]
  },
  { path: '**', redirectTo: '/chat' }
];
