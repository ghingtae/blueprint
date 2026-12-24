"use client";

import { useActionState } from "react";
import { placeOrderAction } from "@/app/orders/actions";

export function CheckoutForm({ id }: { id: string }) {
  const [, submit] = useActionState((_: unknown, form: FormData) => placeOrderAction(form), id);
  return <form action={submit} />;
}
