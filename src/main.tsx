import React from 'react';
import ReactDOM from 'react-dom/client';
import { App } from './App';
import './index.css';

interface ErrorBoundaryState {
  error: Error | null;
  copied: boolean;
}

class ErrorBoundary extends React.Component<{ children: React.ReactNode }, ErrorBoundaryState> {
  constructor(props: { children: React.ReactNode }) {
    super(props);
    this.state = { error: null, copied: false };
  }

  static getDerivedStateFromError(error: Error): Partial<ErrorBoundaryState> {
    return { error };
  }

  render() {
    if (this.state.error) {
      const msg = this.state.error.message || 'Unknown render error';
      const stack = this.state.error.stack || '';
      const fullText = `${msg}\n\n${stack}`.trim();
      return (
        <div className="flex min-h-screen w-screen items-center justify-center bg-[#09090b] p-6 text-[#fafafa]">
          <div className="w-full max-w-xl rounded-[12px] border border-[#d4af37]/35 bg-[#111113] p-6 shadow-2xl">
            <div className="text-[16px] font-semibold text-[#e5c354]">
              Hideout Warrior — UI Error
            </div>
            <p className="mt-2 text-[13px] text-[#a1a1aa]">
              An unexpected error occurred while rendering the interface.
            </p>
            <pre className="mt-4 max-h-64 overflow-auto rounded-[8px] border border-[#27272a] bg-[#09090b] p-3 text-[11.5px] text-[#fb7185] whitespace-pre-wrap">
              {fullText}
            </pre>
            <div className="mt-4 flex items-center gap-2.5">
              <button
                type="button"
                onClick={() => {
                  void navigator.clipboard?.writeText(fullText);
                  this.setState({ copied: true });
                }}
                className="rounded-[8px] border border-[#d4af37]/40 bg-[#d4af37]/15 px-3.5 py-1.5 text-[12.5px] font-medium text-[#e5c354] hover:bg-[#d4af37]/25 cursor-pointer"
              >
                {this.state.copied ? 'Copied' : 'Copy Error'}
              </button>
              <button
                type="button"
                onClick={() => window.location.reload()}
                className="rounded-[8px] border border-[#27272a] bg-[#18181b] px-3.5 py-1.5 text-[12.5px] font-medium text-[#fafafa] hover:bg-[#27272a] cursor-pointer"
              >
                Reload App
              </button>
            </div>
          </div>
        </div>
      );
    }
    return this.props.children;
  }
}

ReactDOM.createRoot(document.getElementById('root')!).render(
  <React.StrictMode>
    <ErrorBoundary>
      <App />
    </ErrorBoundary>
  </React.StrictMode>
);
