import { Component, signal } from '@angular/core';
import { CommonModule } from '@angular/common';
import { FormsModule } from '@angular/forms';
import { Router } from '@angular/router';
import { AuthService } from '../../services/auth.service';

@Component({
  selector: 'app-auth',
  standalone: true,
  imports: [CommonModule, FormsModule],
  templateUrl: './auth.component.html',
  styleUrls: ['./auth.component.scss']
})
export class AuthComponent {
  mode = signal<'login' | 'register'>('login');
  loading = signal(false);
  error = signal('');

  loginEmail = '';
  loginPassword = '';

  regUsername = '';
  regEmail = '';
  regPassword = '';

  constructor(private authService: AuthService, private router: Router) {
    if (this.authService.isLoggedIn()) {
      this.router.navigate(['/chat']);
    }
  }

  onLogin() {
    if (!this.loginEmail || !this.loginPassword) return;
    this.loading.set(true);
    this.error.set('');
    this.authService.login(this.loginEmail, this.loginPassword).subscribe({
      next: () => this.router.navigate(['/chat']),
      error: (e) => {
        this.error.set(e.error?.message || 'Login failed');
        this.loading.set(false);
      }
    });
  }

  onRegister() {
    if (!this.regUsername || !this.regEmail || !this.regPassword) return;
    this.loading.set(true);
    this.error.set('');
    this.authService.register(this.regUsername, this.regEmail, this.regPassword).subscribe({
      next: () => this.router.navigate(['/chat']),
      error: (e) => {
        this.error.set(e.error?.message || 'Registration failed');
        this.loading.set(false);
      }
    });
  }

  toggle() {
    this.mode.update(m => m === 'login' ? 'register' : 'login');
    this.error.set('');
  }
}
