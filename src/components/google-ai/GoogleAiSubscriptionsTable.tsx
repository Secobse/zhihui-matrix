import type { GoogleAiAccountView, GoogleAiPortalTarget } from "../../types";
import { GoogleAiSubscriptionRow } from "./GoogleAiSubscriptionRow";

export interface GoogleAiSubscriptionsTableProps {
  readonly isDesktop: boolean;
  readonly accounts: readonly GoogleAiAccountView[];
  readonly recommendedAccountId: string | null;
  readonly refreshingAll: boolean;
  readonly refreshingId: string | null;
  readonly nowMs: number;
  readonly formatTokens: (n: number) => string;
  readonly formatCost: (usd: number) => string;
  readonly onRefreshSingle: (accountId: string) => void;
  readonly onSetActive: (accountId: string) => void;
  readonly onOpenAgyAuth: (account: GoogleAiAccountView) => void;
  readonly onQuickClipboardCalibrate: (account: GoogleAiAccountView) => void;
  readonly onOpenCalibrate: (account: GoogleAiAccountView) => void;
  readonly onOpenEdit: (account: GoogleAiAccountView) => void;
  readonly onDelete: (accountId: string) => Promise<void>;
  readonly onOpenPortal: (
    target: GoogleAiPortalTarget,
    chromeProfileDir: string
  ) => void;
}

export function GoogleAiSubscriptionsTable({
  isDesktop,
  accounts,
  recommendedAccountId,
  refreshingAll,
  refreshingId,
  nowMs,
  formatTokens,
  formatCost,
  onRefreshSingle,
  onSetActive,
  onOpenAgyAuth,
  onQuickClipboardCalibrate,
  onOpenCalibrate,
  onOpenEdit,
  onDelete,
  onOpenPortal,
}: GoogleAiSubscriptionsTableProps) {
  return (
    <div className="vb-card p-3 sm:p-3.5">
      <div
        role="region"
        tabIndex={0}
        aria-label="Google AI 订阅额度矩阵表"
        className="overflow-x-auto outline-none"
      >
        <table
          className="vb-table w-full min-w-[864px] text-left text-xs"
          style={{ borderSpacing: "0 6px" }}
        >
          <thead>
            <tr>
              <th scope="col" className="w-[23%] min-w-[196px] py-2.5 pr-2.5 pl-3">
                订阅账号与隔离环境
              </th>
              <th scope="col" className="w-[42%] min-w-[352px] px-2 py-2.5">
                实时配额池与重置倒计时
              </th>
              <th scope="col" className="w-[19%] min-w-[160px] px-2 py-2.5">
                续费周期与实测产出
              </th>
              {isDesktop && (
                <th
                  scope="col"
                  className="w-[16%] min-w-[156px] py-2.5 pr-3 pl-2 text-right"
                >
                  快捷操作
                </th>
              )}
            </tr>
          </thead>
          <tbody>
            {accounts.map((account) => (
              <GoogleAiSubscriptionRow
                key={account.id}
                isDesktop={isDesktop}
                account={account}
                recommendedAccountId={recommendedAccountId}
                isRefreshing={refreshingAll || refreshingId === account.id}
                nowMs={nowMs}
                formatTokens={formatTokens}
                formatCost={formatCost}
                onRefreshSingle={onRefreshSingle}
                onSetActive={onSetActive}
                onOpenAgyAuth={onOpenAgyAuth}
                onQuickClipboardCalibrate={onQuickClipboardCalibrate}
                onOpenCalibrate={onOpenCalibrate}
                onOpenEdit={onOpenEdit}
                onDelete={onDelete}
                onOpenPortal={onOpenPortal}
              />
            ))}
          </tbody>
        </table>
      </div>
    </div>
  );
}
