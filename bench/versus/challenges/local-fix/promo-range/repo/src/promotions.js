// Campaign timestamps are ISO-8601 instants; the end is the first instant
// at which the promotion is no longer offered.
export function isPromotionActive(promotion, at) {
  const now = new Date(at).getTime();
  const start = new Date(promotion.startsAt).getTime();
  const end = new Date(promotion.endsAt).getTime();
  return now > start && now < end;
}

export function promotionDiscount(subtotalCents, promotion, at) {
  if (!promotion || !isPromotionActive(promotion, at)) return 0;
  if (subtotalCents < promotion.minimumCents) return 0;
  return Math.min(subtotalCents, promotion.discountCents);
}
