"use server";

import { placeOrder } from "@/ordering/infrastructure/assembly";

export async function placeOrderAction(form: FormData) {
  return placeOrder({ productId: String(form.get("productId")) });
}
