import { useEffect, useRef, useState } from 'react';
import { Bot, RefreshCw, Send } from 'lucide-react';
import {
  Badge,
  Button,
  Card,
  CardContent,
  CardDescription,
  CardHeader,
  CardTitle,
  Input,
} from '@/components/ui';
import { api, isTauri } from '@/lib/api';
import { formatTimeShort } from '@/lib/format';
import type { AdvisorMessage, AppConfig } from '@/types';

const QUICK_PROMPTS = [
  'Best flip for my current wallet?',
  'Check my 10 slots for undercuts',
  'Analyze bait-wall risk on pinned pair',
  'Highest Profit/10k Gold play right now?',
];

export function formatCompatLabel(protocol: string): string {
  switch (protocol) {
    case 'anthropic':
      return 'Anthropic-compat';
    case 'gemini':
      return 'Gemini-compat';
    default:
      return 'OpenAI-compat';
  }
}

export interface AiAdvisorChatProps {
  config: AppConfig;
  onNotify: (msg: string, tone?: 'gold' | 'emerald' | 'rose' | 'zinc') => void;
  compact?: boolean;
}

export function AiAdvisorChat({ config, onNotify, compact = false }: AiAdvisorChatProps) {
  const [messages, setMessages] = useState<AdvisorMessage[]>([
    {
      id: 'welcome',
      role: 'assistant',
      content:
        'Ready to analyze your live Alt-scanned order books, 10 active Currency Exchange slots, and multi-asset wallet. Ask a question or pick a quick prompt below.',
      timestampMs: Date.now(),
      modeUsed: config.aiToolMode,
      modelUsed: config.aiModel || 'auto',
    },
  ]);
  const [chatInput, setChatInput] = useState('');
  const [chatLoading, setChatLoading] = useState(false);
  const chatBottomRef = useRef<HTMLDivElement | null>(null);

  useEffect(() => {
    chatBottomRef.current?.scrollIntoView({ behavior: 'smooth' });
  }, [messages, chatLoading]);

  async function handleSendPrompt(promptText?: string) {
    const text = (promptText ?? chatInput).trim();
    if (!text || chatLoading) return;

    const browserBlocked = !isTauri() && !config.allowBrowserAiChat;
    if (browserBlocked) {
      onNotify(
        'Browser WebUI AI Chat is disabled in Settings -> AI & MCP (opt-in required for remote browsers).',
        'rose'
      );
      return;
    }

    const userMsg: AdvisorMessage = {
      id: `u-${Date.now()}`,
      role: 'user',
      content: text,
      timestampMs: Date.now(),
    };
    const nextHistory = [...messages, userMsg];
    setMessages(nextHistory);
    setChatInput('');
    setChatLoading(true);

    try {
      const resp = await api.sendAdvisorChat(
        text,
        nextHistory.slice(-10).map((m) => ({ role: m.role, content: m.content }))
      );
      setMessages((prev) => [
        ...prev,
        {
          id: `a-${Date.now()}`,
          role: 'assistant',
          content: resp.reply,
          timestampMs: Date.now(),
          modeUsed: resp.modeUsed,
          modelUsed: resp.modelUsed,
        },
      ]);
    } catch (err) {
      const msg = err instanceof Error ? err.message : 'AI Advisor request failed';
      setMessages((prev) => [
        ...prev,
        {
          id: `err-${Date.now()}`,
          role: 'assistant',
          content: `Could not reach AI provider (${msg}). Verify your compat Base URL, API key, and Model ID in Settings -> AI & MCP.`,
          timestampMs: Date.now(),
          modeUsed: 'error',
        },
      ]);
    } finally {
      setChatLoading(false);
    }
  }

  return (
    <Card className="flex flex-col">
      <CardHeader className="flex-wrap">
        <div>
          <CardTitle>
            <Bot className="h-4 w-4 text-[#d4af37]" />
            <span>Hideout Warrior AI Advisor</span>
          </CardTitle>
          <CardDescription>
            Grounded in your live Alt-scanned order books, 10 exchange slots, and multi-asset wallet.
          </CardDescription>
        </div>
        <div className="flex flex-wrap items-center gap-2">
          <Badge variant="gold">
            {formatCompatLabel(config.aiProtocol)} &middot; {config.aiModel || 'Not Selected'}
          </Badge>
          <Badge variant={config.aiToolMode === 'auto' ? 'indigo' : 'emerald'}>
            {config.aiToolMode === 'auto' ? 'Tool Calling (Auto)' : 'Snapshot Context'}
          </Badge>
        </div>
      </CardHeader>

      <CardContent className="flex flex-col gap-3.5">
        {!isTauri() && !config.allowBrowserAiChat && (
          <div className="rounded-[9px] border border-[#f59e0b]/30 bg-[#f59e0b]/10 px-3.5 py-2.5 text-[12px] text-[#fbbf24]">
            Browser WebUI AI Chat is locked by default. Enable{' '}
            <strong>Allow Browser AI Chat</strong> in <strong>Settings &rarr; AI &amp; MCP</strong>{' '}
            to chat remotely over Tailscale.
          </div>
        )}

        <div className="flex flex-wrap gap-2">
          {QUICK_PROMPTS.map((prompt) => (
            <button
              key={prompt}
              type="button"
              disabled={chatLoading}
              onClick={() => void handleSendPrompt(prompt)}
              className="rounded-full border border-[#27272a] bg-[#141417] px-3 py-1 text-[11.5px] text-[#a1a1aa] transition-colors hover:border-[#d4af37]/40 hover:text-[#f6e08b] cursor-pointer disabled:opacity-45"
            >
              {prompt}
            </button>
          ))}
        </div>

        <div
          className={`flex flex-col gap-3 overflow-y-auto rounded-[10px] border border-[#27272a] bg-[#0c0c0e] p-4 ${
            compact ? 'h-[calc(100vh-340px)] min-h-[240px]' : 'h-[340px]'
          }`}
        >
          {messages.map((msg) => {
            const isUser = msg.role === 'user';
            return (
              <div
                key={msg.id}
                className={`flex flex-col gap-1 ${isUser ? 'items-end' : 'items-start'}`}
              >
                <div
                  className={`max-w-[85%] rounded-[10px] border px-3.5 py-2.5 text-[12.5px] leading-relaxed whitespace-pre-wrap ${
                    isUser
                      ? 'border-[#d4af37]/35 bg-[#d4af37]/12 text-[#fafafa]'
                      : 'border-[#27272a] bg-[#141417] text-[#e4e4e7]'
                  }`}
                >
                  {msg.content}
                </div>
                <div className="mono flex items-center gap-2 px-1 text-[10px] text-[#71717a]">
                  <span>{formatTimeShort(msg.timestampMs)}</span>
                  {!isUser && msg.modeUsed && <span>&middot; {msg.modeUsed}</span>}
                </div>
              </div>
            );
          })}
          {chatLoading && (
            <div className="flex items-center gap-2 text-[12px] text-[#a1a1aa]">
              <RefreshCw className="h-3.5 w-3.5 animate-spin text-[#d4af37]" />
              <span>Querying live market snapshot &amp; wallet context...</span>
            </div>
          )}
          <div ref={chatBottomRef} />
        </div>

        <form
          className="flex items-center gap-2"
          onSubmit={(e) => {
            e.preventDefault();
            void handleSendPrompt();
          }}
        >
          <Input
            value={chatInput}
            onChange={(e) => setChatInput(e.target.value)}
            placeholder="Ask about your pinned pair, 10 slots, gold efficiency, or multi-hop flips..."
            disabled={chatLoading}
          />
          <Button variant="gold" type="submit" disabled={chatLoading || !chatInput.trim()}>
            <Send className="h-3.5 w-3.5" />
            Send
          </Button>
        </form>
      </CardContent>
    </Card>
  );
}
