import "server-only";
import type { PlaceOrder } from "@/ordering/application/placeOrder";

export const placeOrder: PlaceOrder = async (draft) => draft.productId;
