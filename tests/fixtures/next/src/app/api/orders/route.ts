import { placeOrder } from "@/ordering/infrastructure/assembly";

export async function POST(request: Request) {
  return Response.json({ orderId: await placeOrder(await request.json()) });
}
